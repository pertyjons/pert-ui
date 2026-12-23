//! Presentation scheduling and the recovery policies behind it: component
//! failure backoff, per-window surface retries and the one device recreation.
use super::*;
use crate::host::HostIntegration;

// This allowance spans update, input and paint errors. Only a successfully
// presented frame resets it; successful flushes cannot hide repeated paint errors.
#[derive(Default)]
pub(super) struct ComponentRecovery {
    attempts: u8,
    pub(super) retry_at: Option<Duration>,
    pub(super) error: Option<AppError>,
}
impl ComponentRecovery {
    pub(super) fn handle(
        &mut self,
        app: &mut crate::app::Running,
        error: AppError,
        now: Duration,
    ) -> Result<Duration, AppError> {
        app.host.runtime.cancel_input()?;
        let (action, error) = app.handle_error(error)?;
        if action == crate::ErrorAction::Retry
            && let Some(deadline) = self.retry(now)
        {
            self.error = Some(error);
            return Ok(deadline);
        }
        Err(error)
    }
    /// Handles an application-service failure without cancelling a specific
    /// window's input.
    pub(super) fn handle_service(
        &mut self,
        app: &mut crate::app::Running,
        error: AppError,
        now: Duration,
    ) -> Result<Duration, AppError> {
        let (action, error) = app.handle_error(error)?;
        if action == crate::ErrorAction::Retry
            && let Some(deadline) = self.retry(now)
        {
            self.error = Some(error);
            return Ok(deadline);
        }
        Err(error)
    }
    fn retry(&mut self, now: Duration) -> Option<Duration> {
        if self.attempts >= 3 {
            return None;
        }
        let deadline = now.checked_add(Duration::from_millis(100 << self.attempts))?;
        self.attempts += 1;
        self.retry_at = Some(deadline);
        Some(deadline)
    }
    pub(super) fn waiting(&self, now: Duration) -> bool {
        self.retry_at.is_some_and(|deadline| now < deadline)
    }
}

/// One window's surface-acquisition retry budget. A presented frame restores
/// it, and so does a recreated device, through `NativeState::device_recreated`.
#[derive(Default)]
pub(super) struct SurfaceRetries {
    failures: u8,
}
impl SurfaceRetries {
    pub(super) fn retry_delay(&mut self) -> Result<Duration, AppError> {
        if self.failures >= 3 {
            return Err(AppError::Surface(
                "acquisition did not recover after three retries".into(),
            ));
        }
        self.failures += 1;
        Ok(Duration::from_millis(16 * u64::from(self.failures)))
    }
    pub(super) fn presented(&mut self) {
        self.failures = 0;
    }
}

/// The application's single allowance for recreating the shared GPU device.
#[derive(Default)]
pub(super) struct DeviceRecovery {
    recovered: bool,
}
impl DeviceRecovery {
    fn device_lost(&mut self, message: String) -> Result<(), AppError> {
        if self.recovered {
            return Err(AppError::DeviceLost(message));
        }
        self.recovered = true;
        Ok(())
    }
}

// A compositor may withhold a redraw indefinitely while a Wayland window is
// minimized. Keep accumulated state/deadlines, but neither evaluate nor wake for
// presentation until the outstanding native redraw arrives.
fn prepare_updates(
    runtime: &mut crate::Runtime,
    now: Duration,
    ready: bool,
) -> Result<usize, RuntimeError> {
    if ready && runtime.next_deadline().is_some_and(|time| time <= now) {
        Ok(runtime.flush(now)?.components_updated)
    } else {
        // No flush now, so a tool's request is answered from the last one
        // rather than stranded behind a redraw the compositor may withhold.
        runtime.service_inspection()?;
        Ok(0)
    }
}

/// Whether the selected window may flush due updates on this turn: when no
/// native redraw is outstanding, or when a capture job waits for it. A
/// capture is an explicit, bounded request, so it is flushed for and rendered
/// offscreen on the turn it arrives rather than after a redraw the compositor
/// may withhold indefinitely (a minimized Wayland window).
fn updates_ready(
    runtime: &crate::Runtime,
    root: &crate::NativeWindowId,
    redraw_pending: bool,
) -> bool {
    !redraw_pending
        || runtime
            .pending_captures()
            .iter()
            .any(|job| job.window() == root.id())
}

fn presentation_deadline(
    ready: bool,
    runtime: Option<Duration>,
    retry: Option<Duration>,
) -> Option<Duration> {
    if !ready {
        return None;
    }
    match (runtime, retry) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

pub(super) fn reselect(
    runtime: &mut crate::Runtime,
    root: &crate::NativeWindowId,
) -> Result<Option<bool>, AppError> {
    if !runtime.contains_window(root) {
        return Ok(None);
    }
    let changed = runtime.current_window() != *root;
    if changed {
        runtime.select_window(root)?;
    }
    Ok(Some(changed))
}

/// How many flushes one redraw makes before it paints. Work a flush queues for
/// the next one, such as a command invoked by a timer, takes one more each.
const REDRAW_FLUSHES: usize = 8;

/// Flushes `root` until it can be painted and paints it. Another flush follows
/// when a callback selected another window, whose flush may have left this
/// one's updates pending, or when the flush queued work for the next. `None`
/// when the root was retired or callbacks kept selecting another window.
///
/// # Errors
/// Forwards the flush's, the selection's and the paint's errors;
/// [`crate::DrawError::PendingUpdates`] when every flush queued more work.
pub(super) fn settled_scene(
    runtime: &mut crate::Runtime,
    root: &crate::NativeWindowId,
    now: Duration,
) -> Result<Option<crate::DisplayList>, AppError> {
    let mut remaining = REDRAW_FLUSHES;
    loop {
        remaining -= 1;
        // The time stands still between the flushes, so a short timer is not
        // due again in each; a callback may have flushed ahead of it.
        runtime.flush(now.max(runtime.now()))?;
        match reselect(runtime, root)? {
            None => return Ok(None),
            Some(true) if remaining == 0 => return Ok(None),
            Some(true) => continue,
            Some(false) => {}
        }
        match runtime.paint() {
            // A component may return the same error without queued work.
            Err(crate::DrawError::PendingUpdates)
                if remaining > 0
                    && runtime
                        .next_deadline()
                        .is_some_and(|time| time <= runtime.now()) => {}
            scene => return Ok(Some(scene?)),
        }
    }
}

impl Runner {
    pub(super) fn recover_device(&mut self, message: String) -> Result<(), AppError> {
        self.device_recovery.device_lost(message)?;
        self.current.renderer = None;
        for window in self.parked.values_mut() {
            window.renderer = None;
        }
        self.create_renderer()?;
        let mut ids: Vec<_> = self.parked.keys().copied().collect();
        for window in self.parked.values_mut() {
            if let Some(native) = &window.window {
                window.renderer = Some(
                    self.current
                        .renderer
                        .as_ref()
                        .ok_or_else(|| AppError::Graphics("missing recovery device".into()))?
                        .new_surface(native.clone(), 0, 0)
                        .map_err(AppError::from_renderer)?,
                );
            }
        }
        if let Some(window) = &self.current.window {
            ids.push(window.id());
        }
        for id in ids {
            if self.select_native(id)? {
                self.current.device_recreated();
                self.resize(self.current.size)?;
            }
        }
        Ok(())
    }
    /// The time for the runtime's next flush or service: the event loop's
    /// clock, or the runtime's own time where a callback has already flushed
    /// ahead of it, so the runtime's time never goes back.
    pub(super) fn runtime_now(&self) -> Duration {
        self.start.elapsed().max(self.app.host.runtime.now())
    }
    /// Selects the current native window's root again after callbacks that
    /// may have selected another window: `None` when the root was retired,
    /// otherwise whether another window had been selected.
    ///
    /// # Errors
    /// Forwards the runtime's selection error.
    pub(super) fn reselect_current(&mut self) -> Result<Option<bool>, AppError> {
        reselect(&mut self.app.host.runtime, &self.current.root)
    }
    /// Admits queued commands and window requests, retires closed windows
    /// and schedules every remaining window, returning the earliest
    /// deadline among them. `None` when the application failed, which
    /// `fail` has already reported.
    pub(super) fn schedule_windows(
        &mut self,
        event_loop: &ActiveEventLoop,
    ) -> Option<Option<Duration>> {
        if event_loop.exiting() || self.error.is_some() {
            return None;
        }
        let now = self.start.elapsed();
        let mut next: Option<Duration> = None;
        if self.command_recovery.waiting(now) {
            next = self.command_recovery.retry_at;
        } else {
            match self
                .app
                .host
                .runtime
                .flush_commands()
                .map_err(AppError::from)
                .and_then(|_| self.presentation_requests(event_loop))
                .and_then(|_| self.complete_closes(event_loop))
                .and_then(|_| self.retire_windows())
            {
                Ok(()) => self.command_recovery = ComponentRecovery::default(),
                Err(error) => {
                    return self.fail_commands(event_loop, error).map(Some);
                }
            }
        }
        if event_loop.exiting() || self.error.is_some() {
            return None;
        }
        let mut ids: Vec<_> = self.parked.keys().copied().collect();
        if let Some(window) = &self.current.window {
            ids.push(window.id());
        }
        for id in ids {
            if event_loop.exiting() || self.error.is_some() {
                return None;
            }
            match self.select_native(id) {
                Ok(true) => {
                    if let Some(deadline) = self.schedule_current(event_loop) {
                        next = Some(next.map_or(deadline, |n| n.min(deadline)));
                    }
                    if event_loop.exiting() || self.error.is_some() {
                        return None;
                    }
                }
                Ok(false) => {}
                Err(error) => {
                    return self.fail(event_loop, error).map(Some);
                }
            }
        }
        Some(next)
    }
    pub(super) fn schedule_current(&mut self, event_loop: &ActiveEventLoop) -> Option<Duration> {
        if event_loop.exiting() || self.error.is_some() {
            return None;
        }
        // Read on native event turns, never by adding a display-polling timer.
        // Unknown or unusable monitor rates keep the runtime's 60 Hz fallback.
        let rate = self
            .current
            .window
            .as_ref()
            .and_then(|window| window.current_monitor())
            .and_then(|monitor| monitor.refresh_rate_millihertz())
            .and_then(|rate| crate::PresentationRate::new(f64::from(rate) / 1000.0).ok());
        if let Err(error) = self.app.host.runtime.set_presentation_rate(rate) {
            return self.fail(event_loop, error.into());
        }
        let now = self.start.elapsed();
        let mut next: Option<Duration> = None;
        #[cfg(test)]
        if self.smoke.is_some() {
            match self.smoke_step(event_loop) {
                Ok(deadline) => next = Some(next.map_or(deadline, |time| time.min(deadline))),
                Err(error) => {
                    return self.fail(event_loop, error);
                }
            }
        }
        if self.active() && self.current.component_recovery.waiting(now) {
            next = match (next, self.current.component_recovery.retry_at) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
            if let Err(error) = self.app.host.runtime.service_inspection() {
                return self.fail(event_loop, error.into());
            }
        } else if !self.active() {
            // An occluded, lost or zero-sized window flushes nothing; answer
            // inspection from the last flush so a request is not stranded,
            // and report its captures unavailable rather than leaving them.
            if let Err(error) = self.app.host.runtime.service_inspection() {
                return self.fail(event_loop, error.into());
            }
            self.process_captures();
        } else {
            if self.current.retry_at.is_some_and(|time| time <= now) {
                self.current.retry_at = None;
            }
            // Coalesced motion is delivered once per turn while no redraw is
            // outstanding; during one, the redraw delivers it.
            if !self.current.redraw_pending
                && let Err(error) = self.flush_motion(self.modifiers)
            {
                return self.fail(event_loop, error);
            }
            let ready = updates_ready(
                &self.app.host.runtime,
                &self.current.root,
                self.current.redraw_pending,
            );
            let flush_at = now.max(self.app.host.runtime.now());
            if let Err(error) = prepare_updates(&mut self.app.host.runtime, flush_at, ready) {
                return self.fail(event_loop, error.into());
            }
            // A callback in that flush may have selected another window or
            // retired this one's root; the next scheduling pass closes it.
            match self.reselect_current() {
                Ok(Some(_)) => {}
                Ok(None) => return next,
                Err(error) => {
                    return self.fail(event_loop, error);
                }
            }
            // A capture admitted while the redraw is withheld was flushed for
            // above and is rendered here, so it does not wait on a compositor.
            self.process_captures();
            self.sync_cursor();
            // Only damage presents: an update or pointer motion that changed
            // nothing visible requests no frame.
            self.current.dirty |= self.app.host.runtime.needs_paint();
            if self.current.dirty
                && !self.current.redraw_pending
                && self.current.retry_at.is_none()
                && let Some(window) = &self.current.window
            {
                window.request_redraw();
                self.current.redraw_pending = true;
            }
            let scheduled = presentation_deadline(
                !self.current.redraw_pending,
                self.app.host.runtime.next_deadline(),
                self.current.retry_at,
            );
            next = match (next, scheduled) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
        }
        self.sync_ime();
        next
    }
}

#[cfg(test)]
mod scheduling_tests;
