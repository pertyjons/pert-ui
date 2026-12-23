//! Native window presentation: selecting a window's state, detach, re-dock and
//! activation requests, and close admission.
use super::*;
use crate::host::HostIntegration;

impl Runner {
    pub(super) fn select_native(&mut self, id: WindowId) -> Result<bool, AppError> {
        if self.current.window.as_ref().is_some_and(|w| w.id() == id) {
            if !self.app.host.runtime.contains_window(&self.current.root) {
                return Ok(false);
            }
            self.app.host.runtime.select_window(&self.current.root)?;
            return Ok(true);
        }
        let Some(mut next) = self.parked.remove(&id) else {
            return Ok(false);
        };
        if !self.app.host.runtime.contains_window(&next.root) {
            if self.retired_error.is_none() {
                self.retired_error = next.component_recovery.error.take();
            }
            return Ok(false);
        }
        let previous = std::mem::replace(&mut self.current, next);
        if let Some(window) = &previous.window {
            self.parked.insert(window.id(), previous);
        }
        self.app.host.runtime.select_window(&self.current.root)?;
        Ok(true)
    }
    fn select_root(&mut self, root: &crate::NativeWindowId) -> Result<(), AppError> {
        let native = if self.current.root == *root {
            self.current.window.as_ref().map(|w| w.id())
        } else {
            self.parked
                .iter()
                .find(|(_, w)| w.root == *root)
                .map(|(id, _)| *id)
        }
        .ok_or(RuntimeError::Unmounted)?;
        if !self.select_native(native)? {
            return Err(RuntimeError::Unmounted.into());
        }
        Ok(())
    }
    pub(super) fn retire_windows(&mut self) -> Result<(), AppError> {
        if !self.app.host.runtime.contains_window(&self.current.root) {
            self.select_root(&self.app.host.runtime.primary_window())?;
        }
        retire_closed(
            &mut self.parked,
            &self.app.host.runtime,
            &mut self.retired_error,
        );
        Ok(())
    }
    fn presentation_action(
        &mut self,
        event_loop: &ActiveEventLoop,
        action: &crate::PresentationAction,
    ) -> Result<crate::PresentationStatus, crate::WindowError> {
        use crate::{PresentationAction, PresentationStatus, WindowError};
        match action {
            PresentationAction::Detach { view, options } => {
                let source = self.app.host.runtime.window_of(view)?;
                self.app.host.runtime.select_window(&source)?;
                // A release may select a previously inactive tab before requesting
                // native movement. Apply that retained visibility transition first.
                self.app.host.runtime.flush(self.runtime_now())?;
                let prepared = self
                    .app
                    .host
                    .runtime
                    .prepare_detach(view, options.clone())?;
                let size = options.initial_size();
                let window = Arc::new(
                    event_loop
                        .create_window(
                            Window::default_attributes()
                                .with_title(options.title())
                                .with_inner_size(LogicalSize::new(size.width(), size.height())),
                        )
                        .map_err(|error| WindowError::Creation(error.to_string()))?,
                );
                let size = window.inner_size();
                let renderer = self
                    .current
                    .renderer
                    .as_ref()
                    .ok_or_else(|| WindowError::Surface("GPU is suspended".into()))?
                    .new_surface(window.clone(), size.width, size.height)
                    .map_err(|error| WindowError::Surface(error.to_string()))?;
                let scale = window.scale_factor();
                let viewport =
                    Viewport::from_physical(PhysicalExtent::new(size.width, size.height), scale)?;
                let root = self.app.host.runtime.commit_detach(prepared)?;
                self.app.host.runtime.set_viewport(viewport)?;
                let mut native = NativeState::new(root.clone());
                native.size = size;
                native.window = Some(window.clone());
                native.renderer = Some(renderer);
                native
                    .apply_visibility(&mut self.app.host.runtime, native.shown())
                    .map_err(|error| window_failure(&error))?;
                self.parked.insert(window.id(), native);
                Ok(PresentationStatus::Presented(root))
            }
            PresentationAction::Redock(root) => {
                self.app.host.runtime.redock(root)?;
                Ok(PresentationStatus::Presented(
                    self.app.host.runtime.current_window(),
                ))
            }
            PresentationAction::Close(_) => Err(RuntimeError::StalePresentation.into()),
            PresentationAction::Retitle { window, title } => {
                let native = if self.current.root == *window {
                    self.current.window.as_ref()
                } else {
                    self.parked
                        .values()
                        .find(|native| native.root == *window)
                        .and_then(|native| native.window.as_ref())
                }
                .ok_or(RuntimeError::Unmounted)?;
                if !self.app.host.runtime.contains_window(window) {
                    return Err(RuntimeError::Unmounted.into());
                }
                native.set_title(title);
                Ok(PresentationStatus::Presented(window.clone()))
            }
            PresentationAction::Activate(root) => {
                let native = if self.current.root == *root {
                    self.current.window.as_ref()
                } else {
                    self.parked
                        .values()
                        .find(|native| native.root == *root)
                        .and_then(|native| native.window.as_ref())
                }
                .ok_or(RuntimeError::Unmounted)?;
                if !self.app.host.runtime.contains_window(root) {
                    return Err(RuntimeError::Unmounted.into());
                }
                #[cfg(target_os = "linux")]
                {
                    let _ = native;
                    Ok(PresentationStatus::ActivationUnsupported(root.clone()))
                }
                #[cfg(not(target_os = "linux"))]
                {
                    if native.is_minimized() == Some(true) {
                        native.set_minimized(false);
                    }
                    native.focus_window();
                    Ok(PresentationStatus::ActivationRequested(root.clone()))
                }
            }
        }
    }
    pub(super) fn presentation_requests(
        &mut self,
        event_loop: &ActiveEventLoop,
    ) -> Result<(), AppError> {
        self.window_requests
            .extend(self.app.host.runtime.take_presentation_requests()?);
        while !event_loop.exiting()
            && let Some(request) = self.window_requests.pop_front()
        {
            if let crate::PresentationAction::Close(root) = request.action() {
                self.begin_close(event_loop, root.clone(), Some(request))?;
                continue;
            }
            let status = self
                .presentation_action(event_loop, request.action())
                .unwrap_or_else(crate::PresentationStatus::Failed);
            request.complete(status.clone())?;
            if let crate::PresentationStatus::Failed(error) = &status {
                self.app.handle_window_error(error)?;
            }
            self.retire_windows()?;
            self.app.host.runtime.select_window(&self.current.root)?;
        }
        Ok(())
    }
}

/// The failure a presentation request reports for an error the host met
/// while completing it. Typed runtime and drawing causes stay typed; strings
/// carry only native window-system and GPU causes. An error unrelated to
/// windows (the host's own failure, which ends the application) cancels the
/// request, as shutdown does.
fn window_failure(error: &AppError) -> crate::WindowError {
    use crate::WindowError;
    match error {
        AppError::Runtime(error) => WindowError::Runtime(error.clone()),
        AppError::Drawing(error) => WindowError::from(error.clone()),
        AppError::Shape(error) => WindowError::Shape(*error),
        AppError::Window(message) => WindowError::Creation(message.clone()),
        AppError::UnsupportedGraphics(message)
        | AppError::Graphics(message)
        | AppError::Surface(message)
        | AppError::DeviceLost(message) => WindowError::Surface(message.clone()),
        // The runtime cannot name the renderer's limit type; its text is the cause.
        AppError::Limit(limit) => WindowError::Surface(limit.to_string()),
        AppError::InvalidTitle
        | AppError::EventLoop(_)
        | AppError::ErrorReporting { .. }
        | AppError::WindowErrorReporting { .. }
        | AppError::Shutdown(_) => WindowError::Cancelled,
    }
}

pub(super) struct PendingClose {
    window: crate::NativeWindowId,
    decision: crate::ReadSignal<Option<crate::WindowCloseAction>>,
    requests: Vec<crate::PresentationRequest>,
}
impl Runner {
    fn apply_close(
        &mut self,
        event_loop: &ActiveEventLoop,
        window: &crate::NativeWindowId,
        accepted: bool,
    ) -> Result<crate::PresentationStatus, AppError> {
        if !accepted {
            return Ok(crate::PresentationStatus::CloseRejected);
        }
        self.select_root(window)?;
        if *window == self.app.host.runtime.primary_window() {
            event_loop.exit();
            Ok(crate::PresentationStatus::Closed)
        } else {
            if let Some(refusal) = self.app.host.runtime.detached_close_refusal() {
                return Ok(crate::PresentationStatus::Failed(refusal.into()));
            }
            let status = self.app.host.runtime.close_detached_window()?;
            self.retire_windows()?;
            Ok(status)
        }
    }
    pub(super) fn begin_close(
        &mut self,
        event_loop: &ActiveEventLoop,
        window: crate::NativeWindowId,
        request: Option<crate::PresentationRequest>,
    ) -> Result<(), AppError> {
        if let Some(pending) = self
            .closing
            .iter_mut()
            .find(|pending| pending.window == window)
        {
            if let Some(request) = request {
                if pending.requests.len() >= crate::Runtime::MAX_WINDOW_REQUESTS {
                    request.complete(crate::PresentationStatus::Failed(
                        RuntimeError::WindowRequestFull.into(),
                    ))?;
                } else {
                    pending.requests.push(request);
                }
            }
            return Ok(());
        }
        // A close queued for a window an earlier request already closed is a
        // failed presentation request, reported as other requests' failures
        // are, not a component failure for error recovery.
        if !self.app.host.runtime.contains_window(&window) {
            if let Some(request) = request {
                let failure = crate::WindowError::Runtime(RuntimeError::Unmounted);
                request.complete(crate::PresentationStatus::Failed(failure.clone()))?;
                self.app.handle_window_error(&failure)?;
            }
            return Ok(());
        }
        // The close supersedes what an affected window recorded to focus on
        // reactivation, whatever the decision.
        let affected = crate::app::close::affected_roots(&self.app.host.runtime, &window);
        forget_reactivation(
            std::iter::once(&mut self.current).chain(self.parked.values_mut()),
            &affected,
        );
        let now = self.runtime_now();
        // Settling could retry a backing-off window's update before its
        // deadline, so while any window backs off nothing is flushed.
        let settle = !backing_off(
            std::iter::once(&self.current).chain(self.parked.values()),
            now,
        );
        let admission =
            crate::app::close::prepare_close(&mut self.app.host.runtime, &affected, settle, now)
                .map_err(AppError::from)
                .and_then(|released| {
                    self.select_root(&window)?;
                    Ok((released, self.app.handle_close(&window)?))
                });
        let (released, admission) = match admission {
            Ok(admission) => admission,
            Err(error) => {
                return self.finish_close_requests(request.into_iter().collect(), Err(error));
            }
        };
        let accepted = match admission {
            crate::NativeCloseAction::Close => true,
            crate::NativeCloseAction::KeepOpen => {
                // The window stays open whether or not focus comes back; a
                // failure to restore it goes to error recovery afterwards.
                let restored =
                    crate::app::close::restore_focus(&mut self.app.host.runtime, released);
                self.finish_close_requests(
                    request.into_iter().collect(),
                    Ok(crate::PresentationStatus::CloseRejected),
                )?;
                return restored.map_err(AppError::from);
            }
            crate::NativeCloseAction::Defer(decision) => {
                if let Err(error) = self.app.host.runtime.read_signal(&decision) {
                    return self
                        .finish_close_requests(request.into_iter().collect(), Err(error.into()));
                }
                self.closing.push(PendingClose {
                    window,
                    decision,
                    requests: request.into_iter().collect(),
                });
                return Ok(());
            }
        };
        let result = self.apply_close(event_loop, &window, accepted);
        let restored = if matches!(result, Ok(crate::PresentationStatus::Failed(_))) {
            // The window stays open, as after `KeepOpen`.
            crate::app::close::restore_focus(&mut self.app.host.runtime, released)
        } else {
            Ok(())
        };
        self.finish_close_requests(request.into_iter().collect(), result)?;
        restored.map_err(AppError::from)
    }
    /// Completes `requests` with the outcome of a close, then reports a refused
    /// one, so that the receipts hold the refusal even if the report fails.
    fn finish_close_requests(
        &mut self,
        requests: Vec<crate::PresentationRequest>,
        result: Result<crate::PresentationStatus, AppError>,
    ) -> Result<(), AppError> {
        match result {
            Ok(status) => {
                for request in requests {
                    request.complete(status.clone())?;
                }
                if let crate::PresentationStatus::Failed(refusal) = &status {
                    self.app.handle_window_error(refusal)?;
                }
                Ok(())
            }
            Err(error) => {
                let failure = window_failure(&error);
                for request in requests {
                    request.complete(crate::PresentationStatus::Failed(failure.clone()))?;
                }
                Err(error)
            }
        }
    }
    pub(super) fn complete_closes(&mut self, event_loop: &ActiveEventLoop) -> Result<(), AppError> {
        let mut index = 0;
        while index < self.closing.len() {
            if event_loop.exiting() {
                break;
            }
            if !self
                .app
                .host
                .runtime
                .contains_window(&self.closing[index].window)
            {
                self.closing.remove(index);
                continue;
            }
            let Some(action) = self
                .app
                .host
                .runtime
                .read_signal(&self.closing[index].decision)?
            else {
                index += 1;
                continue;
            };
            let accepted = action == crate::WindowCloseAction::Close;
            let pending = self.closing.remove(index);
            let result = self.apply_close(event_loop, &pending.window, accepted);
            self.finish_close_requests(pending.requests, result)?;
        }
        Ok(())
    }
}

/// Forgets the component each window of `affected` recorded to focus again
/// on reactivation: a close supersedes it whatever its decision, and after a
/// kept window a later reactivation restores only what a later deactivation
/// records.
fn forget_reactivation<'a>(
    states: impl IntoIterator<Item = &'a mut NativeState>,
    affected: &[crate::NativeWindowId],
) {
    for state in states {
        if affected.contains(&state.root) {
            state.restore_focus = None;
        }
    }
}

/// Whether any window is waiting out a component-failure backoff at `now`.
fn backing_off<'a>(states: impl IntoIterator<Item = &'a NativeState>, now: Duration) -> bool {
    states
        .into_iter()
        .any(|state| state.component_recovery.waiting(now))
}

/// Drops the native state of windows the runtime has closed, keeping the
/// first pending recovery error among them in `kept`, so `run` returns it at
/// exit as it returns a surviving window's.
fn retire_closed<K>(
    states: &mut std::collections::HashMap<K, NativeState>,
    runtime: &crate::Runtime,
    kept: &mut Option<AppError>,
) {
    states.retain(|_, state| {
        if runtime.contains_window(&state.root) {
            return true;
        }
        if let Some(error) = state.component_recovery.error.take()
            && kept.is_none()
        {
            *kept = Some(error);
        }
        false
    });
}

#[cfg(test)]
mod tests;
