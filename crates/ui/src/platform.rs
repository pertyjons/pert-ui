//! Native event translation and lifecycle. No application-domain actions.
#[cfg(test)]
mod smoke;
#[cfg(test)]
use smoke::Smoke;

#[cfg(test)]
pub(super) fn noto_fonts() -> crate::FontSource {
    crate::FontSource::fixed(
        crate::FontData::from_static(pert_ui_noto::SANS),
        crate::FontData::from_static(pert_ui_noto::SANS_MONO),
    )
    .expect("bundled Noto fonts are valid")
}

use crate::app::Running;
use crate::host::HostIntegration;
use crate::{App, AppError, KeyAction, PhysicalExtent, RuntimeError, Viewport, WidgetId};
use presenter::{Frame, Notice, Presenter, RenderError};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
    event::{ElementState, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
    window::{Window, WindowId},
};
mod clipboard;
mod ime;
mod keyboard;
mod motion;
pub(crate) mod presenter;
mod schedule;
mod windows;
use schedule::{
    ComponentRecovery, DeviceRecovery, SurfaceRetries, earliest, reselect, settled_scene,
};
use windows::PendingClose;

struct GpuEvent {
    generation: u64,
    notice: Notice,
}

/// What crosses the winit event loop from another thread.
enum UserEvent {
    /// A GPU notice from the renderer's callback, guarded by its generation.
    Gpu(GpuEvent),
    /// A live-data wake; the flush that follows drains notified sources.
    Wake,
}

pub(crate) fn run<S: 'static>(app: App<S>) -> Result<(), AppError> {
    if app.title.trim().is_empty() {
        return Err(AppError::InvalidTitle);
    }
    // Before initialization, so a call that cannot run (a second loop in this
    // process, or the wrong thread) fails before the host's content is built.
    let event_loop = EventLoop::<UserEvent>::with_user_event()
        .build()
        .map_err(|e| AppError::EventLoop(e.to_string()))?;
    // The state type ends here: everything after this point is compiled once.
    let app = Running::from(app.start_with(|runtime| {
        runtime.set_clipboard(clipboard::NativeClipboard::new())?;
        Ok(())
    })?);
    drive(event_loop, app)
}

/// Runs a started application's event loop to its end, then shuts its
/// runtime down before the state is dropped.
fn drive(event_loop: EventLoop<UserEvent>, app: Running) -> Result<(), AppError> {
    let mut runner = Runner::new(app, &event_loop);
    let event_loop_error = event_loop
        .run_app(&mut runner)
        .err()
        .map(|e| AppError::EventLoop(e.to_string()));
    let error = terminal_error(
        event_loop_error,
        runner
            .error
            .take()
            .or_else(|| runner.command_recovery.error.take())
            .or_else(|| runner.service_recovery.error.take()),
        runner.current.component_recovery.error.take(),
        runner
            .parked
            .values_mut()
            .map(|window| window.component_recovery.error.take()),
        runner.retired_error.take(),
    )
    .map_or(Ok(()), Err);
    finish_runtime(&mut runner.app.host.runtime, error)
}

/// The failure `run` returns, in [`App::run`]'s precedence: event-loop
/// dispatch, then the runner's own failure, then the current window's pending
/// recovery failure, then a parked window's (the first the iteration yields),
/// then that of a detached window closed while it waited to retry.
fn terminal_error(
    event_loop: Option<AppError>,
    runner: Option<AppError>,
    current: Option<AppError>,
    parked: impl IntoIterator<Item = Option<AppError>>,
    retired: Option<AppError>,
) -> Option<AppError> {
    event_loop
        .or(runner)
        .or(current)
        .or_else(|| parked.into_iter().flatten().next())
        .or(retired)
}

// Finalize even when the event loop did not call exiting. Kept independent of
// native handles so terminal result ownership is verifiable headlessly; the
// headless application and a failed initializer end through it too, which is
// why it passes any success value through.
pub(crate) fn finish_runtime<T>(
    runtime: &mut crate::Runtime,
    result: Result<T, AppError>,
) -> Result<T, AppError> {
    runtime.shutdown();
    let mut errors = runtime.take_shutdown_errors().into_iter();
    if let Some(first) = errors.next() {
        Err(AppError::Shutdown(crate::AppShutdownError::new(
            result.err(),
            first,
            errors,
        )))
    } else {
        result
    }
}

struct Runner {
    current: NativeState,
    parked: std::collections::HashMap<WindowId, NativeState>,
    device_recovery: DeviceRecovery,
    command_recovery: ComponentRecovery,
    service_recovery: ComponentRecovery,
    closing: Vec<PendingClose>,
    /// Accepted window requests not yet attempted. They outlive a failure of
    /// the one before them and continue once its backoff ends.
    window_requests: std::collections::VecDeque<crate::PresentationRequest>,
    app: Running,
    proxy: EventLoopProxy<UserEvent>,
    display: winit::event_loop::OwnedDisplayHandle,
    start: Instant,
    generation: u64,
    error: Option<AppError>,
    /// The pending recovery error of a detached window closed while it waited
    /// to retry, which `run` returns at exit as it returns a surviving
    /// window's. One is kept: selection among several is unspecified.
    retired_error: Option<AppError>,
    /// The modifiers the window system last reported. It reports changes only,
    /// while the runtime forgets them whenever it cancels input.
    modifiers: HeldModifiers,
    #[cfg(test)]
    smoke: Option<Smoke>,
}
impl Runner {
    fn new(app: Running, event_loop: &EventLoop<UserEvent>) -> Self {
        let proxy = event_loop.create_proxy();
        let display = event_loop.owned_display_handle();
        // A waker taken during initialization shares the runtime's flag, so it
        // works once delivery exists; installing it here gives both `App::run`
        // and native smoke checks identical wake delivery.
        let wake_proxy = proxy.clone();
        app.host
            .runtime
            .set_wake_delivery(move || wake_proxy.send_event(UserEvent::Wake).is_ok());
        // This host renders capture jobs offscreen with each window's renderer.
        app.host.runtime.set_capture_support(true);
        let current = NativeState::new(app.host.runtime.primary_window());
        Self {
            current,
            parked: std::collections::HashMap::new(),
            device_recovery: DeviceRecovery::default(),
            command_recovery: ComponentRecovery::default(),
            service_recovery: ComponentRecovery::default(),
            closing: Vec::new(),
            window_requests: std::collections::VecDeque::new(),
            app,
            proxy,
            display,
            start: Instant::now(),
            generation: 0,
            error: None,
            retired_error: None,
            modifiers: HeldModifiers::default(),
            #[cfg(test)]
            smoke: None,
        }
    }
    fn sync_ime(&mut self) {
        let runtime = &self.app.host.runtime;
        let Some(window) = &self.current.window else {
            return;
        };
        let input = runtime.text_input_state();
        if self.current.ime.reconcile(runtime) {
            self.current.ime_area = None;
            window.set_ime_allowed(false);
            window.set_ime_allowed(self.current.ime.wanted());
        }
        let Some((_, state)) = input else {
            return;
        };
        let scale = runtime.viewport().scale();
        if self.current.ime_area == Some((state.caret, scale)) {
            return;
        }
        self.current.ime_area = Some((state.caret, scale));
        let [x, y, w, h] = state.caret.values();
        window.set_ime_cursor_area(
            PhysicalPosition::new(f64::from(x) * scale, f64::from(y) * scale),
            PhysicalSize::new(f64::from(w) * scale, f64::from(h) * scale),
        );
    }
    fn native_key(&mut self, event: winit::event::KeyEvent) -> Result<(), AppError> {
        use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
        let action = match (event.state, event.repeat) {
            (ElementState::Pressed, false) => KeyAction::Press,
            (ElementState::Pressed, true) => KeyAction::Repeat,
            (ElementState::Released, _) => KeyAction::Release,
        };
        let text = event.text.as_deref();
        let dispatch = self
            .app
            .host
            .runtime
            .command_key_input(keyboard::command_input(
                event.physical_key,
                action,
                &event.key_without_modifiers(),
                &event.logical_key,
                text,
                self.current.ime.is_composing(),
                self.app.host.runtime.keyboard().modifiers(),
            ))?;
        self.sync_ime();
        if let Some(text) = keyboard::admitted_text(
            &dispatch,
            event.state == ElementState::Pressed,
            self.current.ime.is_composing(),
            text,
        ) {
            self.app.host.runtime.text_input(&text)?;
        }
        Ok(())
    }
    fn native_ime(&mut self, event: winit::event::Ime) -> Result<(), AppError> {
        self.current
            .ime
            .receive(&mut self.app.host.runtime, event)?;
        Ok(())
    }
    fn scale_changed(&mut self) -> Result<(), AppError> {
        match &self.current.window {
            Some(window) => self.resize(window.inner_size()),
            None => Ok(()),
        }
    }
    fn occluded(&mut self, occluded: bool, backing_off: bool) -> Result<(), AppError> {
        self.current.occluded = occluded;
        self.current.surface_blocked = false;
        self.sync_visibility()?;
        if occluded {
            // The hide above released focus.
            return Ok(());
        }
        self.current.dirty = true;
        // While backing off, focus returns once the backoff ends, in the
        // window's next redraw.
        if !backing_off && self.current.window_focused && self.active() {
            self.return_focus()?;
        }
        Ok(())
    }
    fn window_focused(&mut self, focused: bool, backing_off: bool) -> Result<(), AppError> {
        if self
            .current
            .window_focused(&mut self.app.host.runtime, focused, backing_off)?
        {
            self.sync_ime();
            self.app.host.runtime.flush(self.runtime_now())?;
        }
        Ok(())
    }
    fn mouse_input(
        &mut self,
        state: ElementState,
        button: winit::event::MouseButton,
    ) -> Result<(), AppError> {
        let button = match button {
            winit::event::MouseButton::Left => crate::PointerButton::Primary,
            winit::event::MouseButton::Right => crate::PointerButton::Secondary,
            winit::event::MouseButton::Middle => crate::PointerButton::Middle,
            winit::event::MouseButton::Back => crate::PointerButton::Back,
            winit::event::MouseButton::Forward => crate::PointerButton::Forward,
            winit::event::MouseButton::Other(id) => crate::PointerButton::Other(id),
        };
        self.pointer(if state == ElementState::Pressed {
            crate::PointerKind::Press(button)
        } else {
            crate::PointerKind::Release(button)
        })
    }
    fn mouse_wheel(&mut self, delta: winit::event::MouseScrollDelta) -> Result<(), AppError> {
        let scale = self.app.host.runtime.viewport().scale();
        let (x, y) = match delta {
            winit::event::MouseScrollDelta::LineDelta(x, y) => (-x * 40.0, -y * 40.0),
            winit::event::MouseScrollDelta::PixelDelta(position) => {
                ((-position.x / scale) as f32, (-position.y / scale) as f32)
            }
        };
        let Ok(delta) = crate::Point::new(x, y) else {
            return Ok(());
        };
        self.pointer(crate::PointerKind::Scroll(delta))
    }
    /// winit reports the change of magnification, positive to grow. An
    /// unusable value, such as NaN or a shrink to nothing, is dropped.
    fn pinch(&mut self, delta: f64) -> Result<(), AppError> {
        match crate::Magnification::new(1.0 + delta as f32) {
            Ok(factor) => self.pointer(crate::PointerKind::Pinch(factor)),
            Err(_) => Ok(()),
        }
    }
    fn pointer(&mut self, kind: crate::PointerKind) -> Result<(), AppError> {
        self.flush_motion(self.modifiers)?;
        self.current.motion.send(&mut self.app.host.runtime, kind)?;
        Ok(())
    }
    fn fail(&mut self, event_loop: &ActiveEventLoop, error: AppError) -> Option<Duration> {
        if !error.is_component_failure() {
            return self.retry_or_exit(event_loop, Err(error));
        }
        self.current.motion.discard();
        let outcome =
            self.current
                .component_recovery
                .handle(&mut self.app, error, self.start.elapsed());
        self.sync_ime();
        if outcome.is_ok() {
            self.current.dirty = true;
        }
        self.retry_or_exit(event_loop, outcome)
    }
    /// Handles a failure from the leading command/window-lifecycle chain in
    /// `schedule_windows`, using its own backoff so a retryable failure waits
    /// out its delay rather than immediately re-running on the second pass of
    /// `about_to_wait`.
    fn fail_commands(&mut self, event_loop: &ActiveEventLoop, error: AppError) -> Option<Duration> {
        let now = self.start.elapsed();
        let outcome = self
            .command_recovery
            .handle_service(&mut self.app, error, now);
        self.retry_or_exit(event_loop, outcome)
    }
    /// Handles a failure from application-wide service work (mailboxes,
    /// intervals, background tasks) using its own backoff independent of any
    /// window's `ComponentRecovery`.
    fn fail_service(&mut self, event_loop: &ActiveEventLoop, error: AppError) -> Option<Duration> {
        let now = self.start.elapsed();
        let outcome = self
            .service_recovery
            .handle_service(&mut self.app, error, now);
        self.retry_or_exit(event_loop, outcome)
    }
    /// Ends the handling of a failure: waits for the retry deadline recovery
    /// gave, which it returns, or keeps the first terminal error and exits.
    fn retry_or_exit(
        &mut self,
        event_loop: &ActiveEventLoop,
        outcome: Result<Duration, AppError>,
    ) -> Option<Duration> {
        match outcome {
            Ok(deadline) => {
                self.wait_until(event_loop, Some(deadline));
                Some(deadline)
            }
            Err(error) => {
                self.error.get_or_insert(error);
                event_loop.exit();
                None
            }
        }
    }
    /// Lets the event loop sleep until `deadline`, or until the next event
    /// without one.
    fn wait_until(&self, event_loop: &ActiveEventLoop, deadline: Option<Duration>) {
        event_loop.set_control_flow(
            deadline
                .and_then(|time| self.start.checked_add(time))
                .map_or(ControlFlow::Wait, ControlFlow::WaitUntil),
        );
    }
    fn active(&self) -> bool {
        self.current.presentable()
    }
    /// Applies the selected window's visibility, derived from its state, to
    /// the runtime in the order every hide and show path shares.
    fn sync_visibility(&mut self) -> Result<(), AppError> {
        let visible = self.current.shown();
        self.current
            .apply_visibility(&mut self.app.host.runtime, visible)
    }
    /// Moves the pointer to a native physical position. Motion is coalesced
    /// and delivered before the next discrete input, on the next scheduling
    /// turn, or in the next redraw; it requests no presentation by itself.
    fn cursor_moved(&mut self, position: PhysicalPosition<f64>) -> Result<(), AppError> {
        self.current.pointer_moved(&self.app.host.runtime, position);
        Ok(())
    }
    /// Shows the runtime's cursor for the pointer's current hit region,
    /// calling the window system only when it changes.
    fn sync_cursor(&mut self) {
        let icon = self.app.host.runtime.cursor_icon();
        let Some(window) = &self.current.window else {
            return;
        };
        if self.current.cursor == Some(icon) {
            return;
        }
        self.current.cursor = Some(icon);
        window.set_cursor(native_cursor(icon));
    }
    /// Creates the selected window's renderer and one for every parked window,
    /// which share its GPU device or software context.
    fn create_renderers(&mut self) -> Result<(), AppError> {
        self.create_renderer()?;
        for state in self.parked.values_mut() {
            let Some(window) = &state.window else {
                continue;
            };
            let renderer = self
                .current
                .renderer
                .as_ref()
                .ok_or_else(|| AppError::Graphics("no GPU device to share".into()))?
                .new_surface(window.clone(), 0, 0)
                .map_err(AppError::from_renderer)?;
            state.renderer = Some(renderer);
        }
        Ok(())
    }
    fn create_renderer(&mut self) -> Result<(), AppError> {
        let Some(window) = self.current.window.clone() else {
            return Ok(());
        };
        self.generation = self
            .generation
            .checked_add(1)
            .ok_or_else(|| AppError::Graphics("GPU generation exhausted".into()))?;
        let generation = self.generation;
        let proxy = self.proxy.clone();
        self.current.renderer = Some(
            Presenter::new(
                self.app.host.software,
                self.display.clone(),
                window,
                0,
                0,
                move |notice| {
                    // An exited event loop has no consumer. GPU callbacks may outlive it;
                    // teardown intentionally discards such notifications, never panics.
                    let _ = proxy.send_event(UserEvent::Gpu(GpuEvent { generation, notice }));
                },
            )
            .map_err(AppError::from_renderer)?,
        );
        Ok(())
    }
    /// Applies a native size. A size beyond the device's largest surface keeps
    /// the renderer's last configuration and leaves the window unpresented until
    /// a size the device accepts; the limit goes to the host's error policy,
    /// which may end the application.
    fn resize(&mut self, size: PhysicalSize<u32>) -> Result<(), AppError> {
        self.current.size = size;
        self.current.surface_blocked = false;
        let limit = match &mut self.current.renderer {
            Some(renderer) => surface_limit(renderer.resize(size.width, size.height))?,
            None => None,
        };
        self.current.oversized = limit.is_some();
        self.sync_visibility()?;
        if let Some(window) = &self.current.window {
            let scale = window.scale_factor();
            self.app.host.runtime.set_viewport(Viewport::from_physical(
                PhysicalExtent::new(size.width, size.height),
                scale,
            )?)?;
        }
        self.current.dirty = true;
        if let Some(limit) = limit {
            let (action, error) = self.app.handle_error(AppError::Limit(limit))?;
            if action == crate::ErrorAction::Exit {
                return Err(error);
            }
        }
        Ok(())
    }
    fn retry(&mut self) -> Result<(), AppError> {
        self.current.retry_at = Some(self.start.elapsed() + self.current.recovery.retry_delay()?);
        self.current.dirty = true;
        Ok(())
    }
    fn redraw(&mut self) -> Result<(), AppError> {
        self.current.redraw_pending = false;
        if !self.current.occluded {
            self.current.surface_blocked = false;
            self.sync_visibility()?;
        }
        if !self.active()
            || self
                .current
                .component_recovery
                .waiting(self.start.elapsed())
        {
            return Ok(());
        }
        if self.current.window_focused && self.current.restore_focus.is_some() {
            self.return_focus()?;
            // Its flush may have retired this window, whose motion then
            // belongs to no other.
            if self.reselect_current()?.is_none() {
                return Ok(());
            }
        }
        self.flush_motion(self.modifiers)?;
        // A callback in the flush may have selected another window, or
        // retired this one's root; another window's scene must not reach
        // this window's renderer. `about_to_wait` closes a retired window.
        let now = self.start.elapsed();
        let Some(scene) = settled_scene(&mut self.app.host.runtime, &self.current.root, now)?
        else {
            self.current.dirty = true;
            return Ok(());
        };
        self.sync_cursor();
        if let (Some(renderer), Some(window)) = (&mut self.current.renderer, &self.current.window) {
            match renderer
                .render(scene, || window.pre_present_notify())
                .map_err(AppError::from_renderer)?
            {
                Frame::Presented => {
                    #[cfg(test)]
                    {
                        self.current.frames += 1;
                    }
                    self.current.component_recovery = ComponentRecovery::default();
                    self.current.exposed = true;
                    self.current.dirty = false;
                    self.current.recovery.presented();
                    self.current.retry_at = None;
                    #[cfg(test)]
                    if let Some(smoke) = &mut self.smoke {
                        smoke.frames += 1;
                    }
                }
                Frame::Retry => self.retry()?,
                Frame::Occluded => {
                    self.current.surface_blocked = true;
                    self.current.retry_at = None;
                    self.sync_visibility()?;
                }
                Frame::Recreate => {
                    renderer
                        .recreate(window.clone())
                        .map_err(AppError::from_renderer)?;
                    self.retry()?;
                }
            }
        }
        self.process_captures();
        Ok(())
    }
    /// Renders the selected window's pending capture jobs with its renderer,
    /// offscreen, and hands each frame to the runtime, once that window has
    /// no updates left to flush. A window that cannot render now completes
    /// its jobs with an error rather than leaving them; a job for a window
    /// this host no longer has is reported unknown. Other windows' jobs wait
    /// for their own turn, which `about_to_wait` gives every window.
    fn process_captures(&mut self) {
        let jobs = self.app.host.runtime.pending_captures();
        if jobs.is_empty() {
            return;
        }
        let now = self.start.elapsed();
        let presentable = self.active();
        let runtime = &mut self.app.host.runtime;
        let flushed = runtime.next_deadline().is_none_or(|time| time > now);
        for job in jobs {
            if job.window() != self.current.root.id() {
                let known = runtime
                    .native_windows()
                    .iter()
                    .any(|root| root.id() == job.window());
                if !known {
                    runtime.complete_capture(&job, Err(crate::CaptureError::UnknownTarget));
                }
                continue;
            }
            if !presentable {
                runtime.complete_capture(&job, Err(crate::CaptureError::SurfaceUnavailable));
                continue;
            }
            if !flushed {
                // The next flush settles the updates; the job is rendered after it.
                continue;
            }
            // Painting the capture takes the window's damage, so the window
            // keeps it for its next presentation; otherwise the screen would
            // go on showing the content from before the change.
            self.current.dirty |= runtime.needs_paint();
            let renderer = &mut self.current.renderer;
            let frame = runtime
                .capture_scene(&job)
                .and_then(|scene| match renderer {
                    Some(renderer) => renderer
                        .render_offscreen(scene)
                        .map_err(capture_render_error),
                    None => Err(crate::CaptureError::SurfaceUnavailable),
                });
            runtime.complete_capture(&job, frame);
        }
    }
    /// Delivers queued pointer motion with `modifiers`, which a cancellation
    /// may have cleared in the runtime since.
    fn flush_motion(&mut self, modifiers: HeldModifiers) -> Result<(), AppError> {
        let runtime = &mut self.app.host.runtime;
        modifiers.restate(runtime)?;
        self.current.motion.flush(runtime)?;
        Ok(())
    }
    fn return_focus(&mut self) -> Result<(), AppError> {
        self.current.return_focus(&mut self.app.host.runtime)
    }
    /// The state of every native window, the selected one first.
    fn states(&self) -> impl Iterator<Item = &NativeState> {
        std::iter::once(&self.current).chain(self.parked.values())
    }
    /// The native windows to visit in turn: the parked ones, then the one
    /// selected when the visit starts.
    fn native_ids(&self) -> Vec<WindowId> {
        self.parked
            .keys()
            .copied()
            .chain(self.current.window.as_ref().map(|window| window.id()))
            .collect()
    }
    /// Creates the application's first native window and its renderer.
    fn open_main_window(&mut self, event_loop: &ActiveEventLoop) -> Result<(), AppError> {
        let window = Arc::new(
            event_loop
                .create_window(main_window_attributes(
                    &self.app.host.title,
                    &self.app.host.window,
                ))
                .map_err(|e| AppError::Window(e.to_string()))?,
        );
        self.current.size = window.inner_size();
        self.current.window = Some(window);
        self.current.occluded = false;
        self.current.surface_blocked = false;
        self.current.exposed = false;
        self.create_renderer()?;
        self.resize(self.current.size)
    }
    /// Gives every native window a renderer again after a suspension.
    fn resume_surfaces(&mut self) -> Result<(), AppError> {
        self.create_renderers()?;
        for id in self.native_ids() {
            if self.select_native(id)? {
                self.resize(self.current.size)?;
            }
        }
        Ok(())
    }
    /// Releases one window's surface, which hides its content.
    fn suspend_window(&mut self, id: WindowId) -> Result<(), AppError> {
        if !self.select_native(id)? {
            return Ok(());
        }
        self.current.window_focused = false;
        self.current.renderer = None;
        self.sync_visibility()?;
        self.current.retry_at = None;
        self.current.redraw_pending = false;
        Ok(())
    }
    /// Brings the runtime up to date before it receives `event`: the motion
    /// that came before it, the updates due and the held modifiers, each for
    /// the events that depend on it. Returns whether the event is still to be
    /// delivered.
    fn settle_before(
        &mut self,
        event: &WindowEvent,
        earlier_modifiers: HeldModifiers,
    ) -> Result<bool, AppError> {
        // Button, wheel and leave boundaries flush through `pointer`.
        // Focus loss must release input before a failed pending update can exit.
        if flushes_motion_first(event) {
            self.flush_motion(earlier_modifiers)?;
        }
        if flushes_updates_first(event) {
            // The flush before input may run callbacks that select another
            // window or retire this one; the input belongs to this window or
            // to none. A key release still reaches the runtime, whose
            // pressed-key state is shared by every window, so the key does
            // not stay pressed; a release no gesture owns commits nothing.
            self.app.host.runtime.flush(self.runtime_now())?;
            if self.reselect_current()?.is_none() && !is_key_release(event) {
                return Ok(false);
            }
        }
        if reads_modifiers(event) {
            self.modifiers.restate(&mut self.app.host.runtime)?;
        }
        Ok(true)
    }
}
impl ApplicationHandler<UserEvent> for Runner {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let result = if self.current.window.is_none() {
            self.open_main_window(event_loop)
        } else if self.current.renderer.is_none() {
            self.resume_surfaces()
        } else {
            Ok(())
        };
        if let Err(error) = result {
            self.fail(event_loop, error);
        }
    }
    fn suspended(&mut self, event_loop: &ActiveEventLoop) {
        // Desktop windows retain native identity; release every surface before
        // suspension and rebuild them on the next resume using one GPU context.
        for id in self.native_ids() {
            if let Err(error) = self.suspend_window(id) {
                self.fail(event_loop, error);
            }
        }
    }
    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        // Motion queued before a change is delivered with the old modifiers.
        let earlier_modifiers = self.modifiers;
        if let WindowEvent::ModifiersChanged(modifiers) = &event {
            self.modifiers = HeldModifiers::reported(*modifiers);
        }
        match self.select_native(id) {
            Ok(true) => {}
            Ok(false) => return,
            Err(error) => {
                self.fail(event_loop, error);
                return;
            }
        }
        let backing_off = self
            .current
            .component_recovery
            .waiting(self.start.elapsed());
        if backing_off && !handled_while_backing_off(&event) {
            self.current
                .note_undelivered(&self.app.host.runtime, &event);
            return;
        }
        if !backing_off {
            match self.settle_before(&event, earlier_modifiers) {
                Ok(true) => {}
                Ok(false) => return,
                Err(error) => {
                    self.current
                        .note_undelivered(&self.app.host.runtime, &event);
                    self.fail(event_loop, error);
                    return;
                }
            }
        }
        let result = match event {
            WindowEvent::CloseRequested => {
                self.begin_close(event_loop, self.current.root.clone(), None)
            }
            WindowEvent::Resized(size) => self.resize(size),
            WindowEvent::ScaleFactorChanged { .. } => self.scale_changed(),
            WindowEvent::Occluded(occluded) => self.occluded(occluded, backing_off),
            WindowEvent::Focused(focused) => self.window_focused(focused, backing_off),
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } => self.native_key(event),
            WindowEvent::Ime(event) => self.native_ime(event),
            WindowEvent::CursorMoved { position, .. } => self.cursor_moved(position),
            WindowEvent::CursorLeft { .. } => self.pointer(crate::PointerKind::Leave),
            WindowEvent::MouseInput { state, button, .. } => self.mouse_input(state, button),
            WindowEvent::MouseWheel { delta, .. } => self.mouse_wheel(delta),
            WindowEvent::PinchGesture { delta, .. } => self.pinch(delta),
            WindowEvent::RedrawRequested => self.redraw(),
            _ => Ok(()),
        };
        if let Err(error) = result {
            self.fail(event_loop, error);
        }
    }
    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        // A wake needs no handling of its own: `about_to_wait` follows, reads the
        // runtime's pending flag through its deadline and flushes.
        let UserEvent::Gpu(event) = event else {
            return;
        };
        if event.generation != self.generation || self.current.renderer.is_none() {
            return;
        }
        let result = match event.notice {
            Notice::Error(message) => Err(AppError::Graphics(message)),
            Notice::Lost(message) => self.recover_device(message),
        };
        if let Err(error) = result {
            self.fail(event_loop, error);
        }
    }
    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        self.closing.clear();
        self.window_requests.clear();
        self.app.host.runtime.shutdown();
    }
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if event_loop.exiting() || self.error.is_some() {
            return;
        }
        if self.schedule_windows(event_loop).is_none() || event_loop.exiting() {
            return;
        }
        // The application's own work runs even when no window flushed: every
        // window hidden, occluded or waiting for a redraw the compositor
        // withholds. A window that flushed above took its share already, so
        // its mailbox handlers ran after its live sources drained.
        let now = self.start.elapsed();
        let mut service_backoff: Option<Duration> = None;
        if self.service_recovery.waiting(now) {
            service_backoff = self.service_recovery.retry_at;
        } else {
            match self
                .app
                .host
                .runtime
                .service_application(self.runtime_now())
            {
                Ok(()) => {
                    self.service_recovery = ComponentRecovery::default();
                }
                Err(error) => {
                    let Some(deadline) = self.fail_service(event_loop, error.into()) else {
                        return;
                    };
                    service_backoff = Some(deadline);
                }
            }
        }
        // Callbacks in either pass may have closed or retired windows, or
        // given one new presentation work; scheduling again settles both on
        // this turn and replaces the deadlines from before the work. A window
        // whose redraw is withheld stays withheld, and a window whose work was
        // done in the first pass finds nothing due.
        let Some(mut next) = self.schedule_windows(event_loop) else {
            return;
        };
        if event_loop.exiting() || self.error.is_some() {
            return;
        }
        next = earliest(
            next,
            service_backoff.or_else(|| self.app.host.runtime.service_deadline()),
        );
        // Work the second pass flushed may itself have retired a root after
        // that pass retired windows; the next turn closes its native window.
        // While command recovery is waiting out its backoff, `schedule_windows`
        // skips that leading chain anyway and already placed its retry deadline
        // in `next`, so waking immediately would spin until the deadline.
        let now = self.start.elapsed();
        if !self.command_recovery.waiting(now) {
            let retired = self.states().any(|state| {
                state.window.is_some() && !self.app.host.runtime.contains_window(&state.root)
            });
            if retired
                || self.app.host.runtime.has_presentation_requests()
                || self.app.host.runtime.has_command_requests()
            {
                next = Some(now);
            }
        }
        self.wait_until(event_loop, next);
    }
}

/// Whether a native event releases a physical key.
fn is_key_release(event: &WindowEvent) -> bool {
    matches!(
        event,
        WindowEvent::KeyboardInput { event, .. }
            if event.state == ElementState::Released
    )
}

/// The window-system cursor the adapter shows for a runtime cursor.
fn native_cursor(icon: crate::CursorIcon) -> winit::window::CursorIcon {
    match icon {
        crate::CursorIcon::ResizeDiagonal => winit::window::CursorIcon::NwseResize,
        crate::CursorIcon::ResizeAntiDiagonal => winit::window::CursorIcon::NeswResize,
        crate::CursorIcon::Move => winit::window::CursorIcon::Move,
        crate::CursorIcon::Grabbing => winit::window::CursorIcon::Grabbing,
        crate::CursorIcon::Copy => winit::window::CursorIcon::Copy,
        crate::CursorIcon::Alias => winit::window::CursorIcon::Alias,
        crate::CursorIcon::NoDrop => winit::window::CursorIcon::NoDrop,
        crate::CursorIcon::Pointer => winit::window::CursorIcon::Pointer,
        crate::CursorIcon::Text => winit::window::CursorIcon::Text,
        crate::CursorIcon::ResizeHorizontal => winit::window::CursorIcon::EwResize,
        crate::CursorIcon::ResizeVertical => winit::window::CursorIcon::NsResize,
        // `Default`, and any cursor added after this mapping.
        _ => winit::window::CursorIcon::Default,
    }
}

/// The main window's native attributes from the validated `App` geometry.
fn main_window_attributes(
    title: &str,
    geometry: &crate::app::MainWindow,
) -> winit::window::WindowAttributes {
    let logical = |size: crate::Size| LogicalSize::new(size.width(), size.height());
    let mut attributes = Window::default_attributes()
        .with_title(title)
        .with_inner_size(logical(geometry.size))
        .with_resizable(geometry.resizable);
    if let Some(min) = geometry.min {
        attributes = attributes.with_min_inner_size(logical(min));
    }
    if let Some(max) = geometry.max {
        attributes = attributes.with_max_inner_size(logical(max));
    }
    attributes
}

// Keep backend types private while retaining portable runtime/drawing causes.
fn capture_render_error(error: RenderError) -> crate::CaptureError {
    match error {
        RenderError::Drawing(error) => error.into(),
        RenderError::Unconfigured => crate::CaptureError::SurfaceUnavailable,
        RenderError::Limit(limit @ crate::LimitError::FrameSize { .. }) => {
            crate::CaptureError::Limit(limit)
        }
        RenderError::Shape(error) => crate::CaptureError::Shape(error),
        error => crate::CaptureError::Backend(error.to_string()),
    }
}

/// Separates a renderer resize's surface-extent limit, which the window
/// survives unpresented, from its other failures, which end the application.
fn surface_limit(result: Result<(), RenderError>) -> Result<Option<crate::LimitError>, AppError> {
    match result {
        Ok(()) => Ok(None),
        Err(RenderError::Limit(
            limit @ (crate::LimitError::SurfaceExtent { .. } | crate::LimitError::FrameSize { .. }),
        )) => Ok(Some(limit)),
        Err(error) => Err(AppError::from_renderer(error)),
    }
}

struct NativeState {
    root: crate::NativeWindowId,
    #[cfg(test)]
    frames: u64,
    window: Option<Arc<Window>>,
    renderer: Option<Presenter>,
    size: PhysicalSize<u32>,
    motion: motion::Motion,
    occluded: bool,
    /// Whether the runtime was last told that this window is hidden.
    hidden: bool,
    /// Native keyboard focus as the window's focus events last reported it.
    /// A window has none until its first gain.
    window_focused: bool,
    surface_blocked: bool,
    /// The window has presented a frame since it was created, so it has been
    /// on screen. Before that, a blocked surface means the window is not on
    /// screen yet rather than hidden.
    exposed: bool,
    /// The last native size exceeds the device's largest surface; the renderer
    /// keeps its previous configuration and nothing is presented until a
    /// resize the device accepts.
    oversized: bool,
    dirty: bool,
    redraw_pending: bool,
    retry_at: Option<Duration>,
    recovery: SurfaceRetries,
    component_recovery: ComponentRecovery,
    restore_focus: Option<WidgetId>,
    /// Whether `restore_focus` was focusable when it lost focus. A widget the
    /// application focused although it is not gets its focus back anyway.
    restore_requires_focusable: bool,
    ime: ime::NativeIme,
    ime_area: Option<(crate::Rect, f64)>,
    /// The cursor last shown, so an unchanged one is not set again.
    cursor: Option<crate::CursorIcon>,
}
impl NativeState {
    fn new(root: crate::NativeWindowId) -> Self {
        Self {
            root,
            #[cfg(test)]
            frames: 0,
            window: None,
            renderer: None,
            size: PhysicalSize::new(0, 0),
            motion: motion::Motion::default(),
            occluded: false,
            hidden: false,
            window_focused: false,
            surface_blocked: false,
            exposed: false,
            oversized: false,
            dirty: true,
            redraw_pending: false,
            retry_at: None,
            recovery: SurfaceRetries::default(),
            component_recovery: ComponentRecovery::default(),
            restore_focus: None,
            restore_requires_focusable: false,
            ime: ime::NativeIme::default(),
            ime_area: None,
            cursor: None,
        }
    }
    /// Whether this window can present now: it exists, has a surface on the
    /// current device and nothing blocks presentation. Scheduling, redraws and
    /// focus restoration follow it.
    fn presentable(&self) -> bool {
        self.has_surface() && !self.presentation_blocked()
    }
    /// Whether the runtime sees this window's content as visible. The one
    /// visibility rule every hide and show path applies to the runtime.
    fn shown(&self) -> bool {
        self.has_surface() && !self.content_hidden()
    }
    fn has_surface(&self) -> bool {
        self.window.is_some() && self.renderer.is_some()
    }
    /// Whether occlusion, a compositor block, an oversized or zero size stops
    /// presentation.
    fn presentation_blocked(&self) -> bool {
        self.occluded || self.surface_blocked || self.unpresentable_size()
    }
    /// Whether the window is hidden, as opposed to only paused. A compositor
    /// block before the window has been on screen is the window not being
    /// shown yet, not a hide: macOS reports a new window's surface occluded
    /// until the window server first shows it. That pauses presentation
    /// without ending input, timers, gestures and open surfaces set up while
    /// the window was being created. Real occlusion arrives as an `Occluded`
    /// window event and hides the window at any time.
    fn content_hidden(&self) -> bool {
        self.occluded || (self.surface_blocked && self.exposed) || self.unpresentable_size()
    }
    fn unpresentable_size(&self) -> bool {
        self.oversized || self.size.width == 0 || self.size.height == 0
    }
    /// Applies a native focus event to the runtime and returns whether it
    /// ended focus the window had, which the caller follows with an IME
    /// update and a flush. A loss without an earlier gain changes nothing:
    /// winit's macOS backend announces every new window's initial state as a
    /// loss before the window becomes key, and treating it as one would end
    /// the focus, timers and gestures of the widget the application focused
    /// while creating the window.
    fn window_focused(
        &mut self,
        runtime: &mut crate::Runtime,
        focused: bool,
        backing_off: bool,
    ) -> Result<bool, AppError> {
        if focused {
            self.window_focused = true;
            // A gain while the window cannot present changes nothing: a window
            // the runtime sees as hidden released its focus when it hid and keeps
            // the remembered target until its redraw restores it, and a window
            // not yet on screen keeps the focus, timers and gestures set up while
            // it was created.
            if !backing_off && self.presentable() {
                self.return_focus(runtime)?;
            }
            return Ok(false);
        }
        if !self.window_focused {
            return Ok(false);
        }
        self.window_focused = false;
        self.release_focus(runtime)?;
        Ok(!backing_off)
    }
    /// Applies `visible` to the runtime's selected window, which must be this
    /// one. A hide records and releases focus first, because the runtime
    /// clears focus when the window hides and the focused widget would
    /// otherwise not be restored when it shows again.
    fn apply_visibility(
        &mut self,
        runtime: &mut crate::Runtime,
        visible: bool,
    ) -> Result<(), AppError> {
        // A repeated hide has no focus to release, and releasing would end what
        // is held in the active window.
        if !visible && !self.hidden {
            self.release_focus(runtime)?;
        }
        runtime.set_window_visible(visible)?;
        if std::mem::replace(&mut self.hidden, !visible) && visible && !self.window_focused {
            // Shown without keyboard focus: a dialog the hide suspended must
            // not take it. Its field returns with the window's focus.
            runtime.forget_suspended_focus();
        }
        Ok(())
    }
    /// Queues a pointer position the window system reported.
    fn pointer_moved(&mut self, runtime: &crate::Runtime, position: PhysicalPosition<f64>) {
        let scale = runtime.viewport().scale();
        if let Ok(point) =
            crate::Point::new((position.x / scale) as f32, (position.y / scale) as f32)
        {
            self.motion.queue_at_scale(point, scale);
        }
    }
    /// Keeps the lasting state of an event a component failure withholds from
    /// the runtime. The window system reports each of these once, so losing
    /// one would leave the window wrong after recovery: where the pointer is,
    /// whether the IME is enabled and whether the window has focus. Key,
    /// button and text input is dropped, as the failure cancelled its context.
    fn note_undelivered(&mut self, runtime: &crate::Runtime, event: &WindowEvent) {
        match event {
            WindowEvent::CursorMoved { position, .. } => self.pointer_moved(runtime, *position),
            WindowEvent::CursorLeft { .. } => self.motion.queue_leave(),
            WindowEvent::Ime(event) => self.ime.note(runtime, event),
            // A redraw restores the remembered widget once the window has
            // focus again.
            WindowEvent::Focused(true) => self.window_focused = true,
            _ => {}
        }
    }
    /// Releases this window's focus, remembering the focused widget.
    fn release_focus(&mut self, runtime: &mut crate::Runtime) -> Result<(), AppError> {
        self.motion.discard();
        if let Some(id) = runtime.focused() {
            self.restore_requires_focusable = runtime.can_focus(&id)?;
            self.restore_focus = Some(id);
        }
        runtime.clear_focus();
        Ok(())
    }
    /// Focuses the remembered widget again; one that is no longer focusable
    /// here passes focus to the next focusable widget instead, unless the
    /// flush before it already focused another, such as in a resumed dialog.
    fn return_focus(&mut self, runtime: &mut crate::Runtime) -> Result<(), AppError> {
        let Some(id) = self.restore_focus.clone() else {
            return Ok(());
        };
        // Whether the widget can take focus is known only once the changes
        // made while the window was inactive or hidden have settled.
        runtime.flush(runtime.now())?;
        if reselect(runtime, &self.root)?.is_none() {
            return Ok(());
        }
        self.restore_focus = None;
        // A widget disabled meanwhile takes no focus, which `Runtime::focus`
        // would give it.
        if runtime.window_of(&id).ok().as_ref() == Some(&self.root)
            && (!self.restore_requires_focusable || runtime.can_focus(&id)?)
        {
            match runtime.focus(&id) {
                Ok(()) => return Ok(()),
                Err(
                    RuntimeError::Hidden | RuntimeError::Unmounted | RuntimeError::ModalBlocked,
                ) => {}
                Err(error) => return Err(error.into()),
            }
        }
        if runtime.focused().is_none() {
            runtime.focus_next(crate::FocusDirection::Forward)?;
        }
        Ok(())
    }
    /// Starts this window over on a recreated device: a fresh surface retry
    /// budget, no pending retry or compositor block, and a frame to present.
    fn device_recreated(&mut self) {
        self.recovery = SurfaceRetries::default();
        self.dirty = true;
        self.retry_at = None;
        self.surface_blocked = false;
    }
}

/// The modifiers the window system last reported, `None` before its first
/// report, when the runtime derives them from the held keys.
#[derive(Clone, Copy, Default)]
struct HeldModifiers(Option<crate::Modifiers>);
impl HeldModifiers {
    fn reported(modifiers: winit::event::Modifiers) -> Self {
        let modifiers = modifiers.state();
        Self(Some(crate::Modifiers {
            shift: modifiers.shift_key(),
            control: modifiers.control_key(),
            alt: modifiers.alt_key(),
            super_key: modifiers.super_key(),
        }))
    }
    fn restate(self, runtime: &mut crate::Runtime) -> Result<(), RuntimeError> {
        self.0
            .map_or(Ok(()), |modifiers| runtime.native_modifiers(modifiers))
    }
}

/// Whether a window handles `event` while it waits to retry a component
/// failure: what the window system tells about the window itself, not input.
fn handled_while_backing_off(event: &WindowEvent) -> bool {
    matches!(
        event,
        WindowEvent::CloseRequested
            | WindowEvent::Resized(_)
            | WindowEvent::ScaleFactorChanged { .. }
            | WindowEvent::Occluded(_)
            | WindowEvent::Focused(_)
            | WindowEvent::RedrawRequested
    )
}

/// Whether pending updates are flushed before `event`, so that it reaches the
/// content as it is now.
fn flushes_updates_first(event: &WindowEvent) -> bool {
    matches!(
        event,
        WindowEvent::KeyboardInput { .. }
            | WindowEvent::Ime(_)
            | WindowEvent::MouseInput { .. }
            | WindowEvent::MouseWheel { .. }
            | WindowEvent::PinchGesture { .. }
            | WindowEvent::Focused(true)
    )
}

/// Whether the runtime must know the held modifiers before `event`: it is a
/// change of them, or a key. Pointer input restates them with its motion.
fn reads_modifiers(event: &WindowEvent) -> bool {
    matches!(
        event,
        WindowEvent::ModifiersChanged(_) | WindowEvent::KeyboardInput { .. }
    )
}

/// Whether coalesced pointer motion is delivered before `event`, preserving
/// order across key input, modifier changes and geometry/scale transitions. A
/// modifier change resolves a drag at the pointer's current position, so the
/// motion that came before it goes first.
fn flushes_motion_first(event: &WindowEvent) -> bool {
    matches!(
        event,
        WindowEvent::KeyboardInput { .. }
            | WindowEvent::ModifiersChanged(_)
            | WindowEvent::Ime(_)
            | WindowEvent::Resized(_)
            | WindowEvent::ScaleFactorChanged { .. }
    )
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod shape_errors;
