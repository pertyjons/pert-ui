//! Resizing, frame steps and their scheduling.

use crate::{
    ActiveRenderer, FrameStats, RendererPreference,
    app::StatsCallback,
    dom::{apply_canvas_buffer_size, log_error, measure_canvas, performance_now},
    events::{apply_focus_move, attach_listeners},
    renderer::PresentOutcome,
    session::SessionState,
};
use pert_ui::host::{
    DisplayList, DrawError, HostIntegration, PresentationAction, PresentationStatus, RuntimeError,
    WindowError,
};
use std::{
    cell::RefCell,
    rc::{Rc, Weak},
    time::Duration,
};
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use web_sys::{MediaQueryList, console};

/// Watches `window.matchMedia("(resolution: {dpr}dppx)")` for monitor DPI and
/// browser-zoom changes.
pub(crate) struct DprWatcher {
    media: MediaQueryList,
    function: js_sys::Function,
    _closure: Closure<dyn FnMut()>,
}

impl Drop for DprWatcher {
    fn drop(&mut self) {
        let _ = self
            .media
            .remove_event_listener_with_callback("change", &self.function);
    }
}

pub(crate) fn arm_dpr_watcher<S: 'static>(state: &Rc<RefCell<SessionState<S>>>) {
    let Ok(mut session) = state.try_borrow_mut() else {
        return;
    };
    if session.shutdown {
        return;
    }
    session.dpr_watcher = None;
    let dpr = session.window.device_pixel_ratio();
    if !dpr.is_finite() || dpr <= 0.0 {
        return;
    }
    let query = format!("(resolution: {dpr}dppx)");
    let Ok(Some(media)) = session.window.match_media(&query) else {
        return;
    };
    let weak = Rc::downgrade(state);
    let closure = Closure::once(move || {
        let Some(state) = weak.upgrade() else { return };
        handle_resize(&state);
        arm_dpr_watcher(&state);
    });
    let function: js_sys::Function = closure.as_ref().unchecked_ref::<js_sys::Function>().clone();
    if media
        .add_event_listener_with_callback("change", &function)
        .is_ok()
    {
        session.dpr_watcher = Some(DprWatcher {
            media,
            function,
            _closure: closure,
        });
    }
}

pub(crate) fn handle_resize<S: 'static>(state: &Rc<RefCell<SessionState<S>>>) {
    {
        let Ok(mut session) = state.try_borrow_mut() else {
            return;
        };
        if session.shutdown {
            return;
        }
        let Ok((viewport, extent)) = measure_canvas(
            &session.window,
            &session.canvas,
            session.presenter.max_side(),
        ) else {
            return;
        };
        if session.canvas.width() == extent.width()
            && session.canvas.height() == extent.height()
            && session.runtime.viewport() == viewport
        {
            return;
        }
        apply_canvas_buffer_size(&session.canvas, extent);
        if let Err(error) = session.presenter.resize(extent) {
            log_error("presenter.resize", &error);
        }
        if let Err(error) = session.runtime.set_viewport(viewport) {
            log_error("runtime.set_viewport", &error);
        }
    }
    request_raf(state);
}

/// Switches a session from a lost WebGPU context to CPU Canvas 2D rendering,
/// rebinding DOM listeners to the replacement canvas element.
fn recover_with_cpu_fallback<S: 'static>(
    state: &Rc<RefCell<SessionState<S>>>,
    scene: DisplayList,
) -> bool {
    let Ok(mut session) = state.try_borrow_mut() else {
        return false;
    };
    if session.shutdown || session.preference == RendererPreference::WebGpu {
        return false;
    }
    let old_canvas = session.canvas.clone();
    match session.presenter.fallback_to_cpu(&old_canvas) {
        Ok(fresh_canvas) => {
            console::warn_1(&JsValue::from_str(
                "pert-ui-web: WebGPU device lost; recovered by falling back to CPU rendering",
            ));
            // The old canvas takes the pointer's remaining events with it.
            session.end_gesture();
            if let Err(error) = session.runtime.cancel_input() {
                log_error("cancel_input", &error);
            }
            let extent = scene.viewport().frame_extent();
            apply_canvas_buffer_size(&fresh_canvas, extent);
            let _ = fresh_canvas.set_attribute("tabindex", "0");
            session.canvas = fresh_canvas.clone();
            session.active_renderer.set(ActiveRenderer::Cpu);
            let ime_input = session.ime.element().cloned();
            let window = session.window.clone();
            let captured = session.pointer_captured.clone();
            if let Ok(listeners) =
                attach_listeners(&fresh_canvas, ime_input.as_ref(), &window, &captured, state)
            {
                session.listeners = listeners;
            }
            session.pending_scene = Some(scene);
            true
        }
        Err(error) => {
            log_error("cpu fallback after device loss", &error);
            false
        }
    }
}

/// The most flushes one frame makes before its paint fails.
const FRAME_FLUSHES: usize = 8;

pub(crate) fn step_frame<S: 'static>(state: &Rc<RefCell<SessionState<S>>>) {
    let mut emitted_stats: Option<(Rc<RefCell<Option<StatsCallback>>>, FrameStats)> = None;
    let mut retry_next_frame = false;
    let mut lost_scene: Option<DisplayList> = None;

    let focus_target = {
        let Ok(mut session) = state.try_borrow_mut() else {
            return;
        };
        if session.shutdown {
            return;
        }
        if !session.visible {
            service_hidden(&mut session);
            drop(session);
            schedule_if_needed(state);
            return;
        }
        let frame_start = performance_now(&session.window);
        let delta_ms = (frame_start - session.last_tick_ms).clamp(0.0, 250.0);
        session.last_tick_ms = frame_start;
        let delta = Duration::from_secs_f64(delta_ms / 1000.0);

        {
            let SessionState {
                runtime,
                app_state,
                on_frame,
                ..
            } = &mut *session;
            if let Some(hook) = on_frame.as_mut() {
                hook(runtime, app_state, delta);
            }
        }

        // Each failure waits before the next attempt; input still flushes.
        let updated = !session.update_retry.waiting(frame_start) && {
            let updated = update(&mut session);
            session.update_retry.record(updated, frame_start);
            updated
        };
        if session.shutdown {
            return;
        }
        let paints = session.runtime.needs_paint();
        let scene = if updated && paints && !session.paint_retry.waiting(frame_start) {
            session.pending_scene = None;
            let scene = settled_scene(&mut session);
            session.paint_retry.record(scene.is_ok(), frame_start);
            scene.inspect_err(|error| log_error("paint", error)).ok()
        } else {
            session.pending_scene.take()
        };

        // After the last flush, which may have moved focus.
        session.sync_cursor();
        let focus_target = session.sync_ime();

        if let Some(scene) = scene {
            let extent = scene.viewport().frame_extent();
            let scale = scene.viewport().scale();
            let render_start = performance_now(&session.window);
            match session.presenter.present(scene.clone()) {
                Ok(PresentOutcome::Presented) => {
                    let render_end = performance_now(&session.window);
                    let stats = FrameStats {
                        renderer: session.presenter.kind(),
                        frame_ms: (render_end - frame_start).max(0.0),
                        render_ms: (render_end - render_start).max(0.0),
                        width: extent.width(),
                        height: extent.height(),
                        scale,
                    };
                    emitted_stats = Some((session.on_stats.clone(), stats));
                }
                Ok(PresentOutcome::Retry) => {
                    session.pending_scene = Some(scene);
                    retry_next_frame = true;
                }
                Ok(PresentOutcome::Recreate) => {
                    let canvas = session.canvas.clone();
                    if let Err(error) = session.presenter.recreate(canvas) {
                        log_error("presenter.recreate", &error);
                        lost_scene = Some(scene);
                    } else {
                        session.pending_scene = Some(scene);
                        retry_next_frame = true;
                    }
                }
                Ok(PresentOutcome::DeviceLost) => {
                    lost_scene = Some(scene);
                }
                Ok(PresentOutcome::Occluded) => {}
                Err(error) => log_error("present", &error),
            }
        }
        focus_target
    };

    // Before a fallback replaces the canvas this may focus.
    apply_focus_move(state, focus_target);

    if let Some(scene) = lost_scene
        && recover_with_cpu_fallback(state, scene)
    {
        // The new renderer may draw shorter sides.
        handle_resize(state);
        retry_next_frame = true;
    }

    // Invoke user stats callback AFTER releasing the `SessionState` borrow to
    // prevent RefCell re-entrancy panics if the callback queries `WebSession`.
    if let Some((callback_slot, stats)) = emitted_stats
        && let Ok(mut slot) = callback_slot.try_borrow_mut()
        && let Some(callback) = slot.as_mut()
    {
        callback(stats);
    }

    if retry_next_frame {
        request_raf(state);
    } else {
        schedule_if_needed(state);
    }
}

/// Runs the application's own work while the page is hidden: the runtime's only
/// window is hidden, so the flush lays out and draws nothing.
fn service_hidden<S>(session: &mut SessionState<S>) {
    let now_ms = performance_now(&session.window);
    if !session.update_retry.waiting(now_ms) {
        let updated = update(session);
        session.update_retry.record(updated, now_ms);
    }
}

/// Flushes the runtime and answers its presentation requests; `false` when a
/// flush failed.
fn update<S>(session: &mut SessionState<S>) -> bool {
    // Sampled after the frame hook, which may have flushed.
    let now = session.runtime_now();
    let mut updated = session.runtime.flush_windows(now);
    if let Err(error) = &updated
        && !(session.runtime.is_closed() && *error == RuntimeError::Closed)
    {
        log_error("flush_windows", error);
    }
    if end_if_closed(session) {
        return false;
    }
    if handle_presentation_requests(session) {
        let now = session.runtime_now();
        let answered = session.runtime.flush_windows(now);
        if let Err(error) = &answered {
            log_error("flush_windows (post-presentation)", error);
        }
        updated = updated.and(answered);
        end_if_closed(session);
    }
    updated.is_ok()
}

/// Ends the session when the application shut its runtime down, which no retry
/// undoes, and returns whether it did.
fn end_if_closed<S>(session: &mut SessionState<S>) -> bool {
    let closed = session.runtime.is_closed();
    if closed {
        session.end_logged();
    }
    closed
}

/// Paints the flushed runtime, flushing again while a flush queued work for the
/// next one, as the native host does.
fn settled_scene<S>(session: &mut SessionState<S>) -> Result<DisplayList, DrawError> {
    // The time stands still, so a short timer is not due again each time.
    let now = session.runtime_now();
    for _ in 1..FRAME_FLUSHES {
        match session.runtime.paint() {
            Err(DrawError::PendingUpdates)
                if session
                    .runtime
                    .next_deadline()
                    .is_some_and(|due| due <= session.runtime.now()) =>
            {
                session
                    .runtime
                    .flush_windows(now.max(session.runtime.now()))?;
            }
            scene => return scene,
        }
    }
    session.runtime.paint()
}

/// Processes queued presentation requests; returns `true` if any were handled.
fn handle_presentation_requests<S>(session: &mut SessionState<S>) -> bool {
    let Ok(requests) = session.runtime.take_presentation_requests() else {
        return false;
    };
    if requests.is_empty() {
        return false;
    }
    let primary = session.runtime.primary_window();
    for request in requests {
        let status = match request.action() {
            PresentationAction::Detach { .. } => PresentationStatus::Failed(WindowError::Creation(
                "Separate OS windows are disabled in the browser.".into(),
            )),
            PresentationAction::Retitle { title, .. } => {
                if let Some(document) = session.window.document() {
                    document.set_title(title);
                }
                PresentationStatus::Presented(primary.clone())
            }
            PresentationAction::Close(_) => PresentationStatus::CloseRejected,
            PresentationAction::Activate(window) => {
                PresentationStatus::ActivationUnsupported(window.clone())
            }
            PresentationAction::Redock(_) => PresentationStatus::Failed(WindowError::Cancelled),
        };
        if let Err(error) = request.complete(status) {
            log_error("presentation_request.complete", &error);
        }
    }
    true
}

/// Schedules the next step: on an animation frame, or on a timer when nothing is
/// due yet or the page is hidden, where the browser runs no animation frames.
pub(crate) fn schedule_if_needed<S: 'static>(state: &Rc<RefCell<SessionState<S>>>) {
    let (needs_raf, target_ms) = {
        let Ok(mut session) = state.try_borrow_mut() else {
            return;
        };
        if session.shutdown || end_if_closed(&mut session) {
            return;
        }
        let now_ms = performance_now(&session.window);
        if !session.visible {
            let target = hidden_target(&session, now_ms);
            drop(session);
            schedule_timeout(state, target);
            return;
        }
        let external_active = session
            .has_active_work
            .as_ref()
            .is_some_and(|predicate| predicate(&session.runtime, &session.app_state));
        // When a failed paint is tried again, if it waits for that.
        let paint_ms = session
            .paint_retry
            .at_ms
            .filter(|at| session.runtime.needs_paint() && now_ms < *at);
        if external_active || session.pending_scene.is_some() {
            (true, None)
        } else if session.update_retry.waiting(now_ms) {
            (false, session.update_retry.at_ms)
        } else if (session.runtime.needs_paint() && paint_ms.is_none())
            || session.runtime.has_command_requests()
            || session.runtime.has_presentation_requests()
        {
            (true, None)
        } else if let Some(deadline) = session.runtime.application_deadline() {
            let now = session.runtime_now();
            if deadline <= now {
                (true, None)
            } else {
                let remaining = deadline.saturating_sub(now);
                let target = now_ms + remaining.as_secs_f64() * 1000.0;
                (false, Some(paint_ms.map_or(target, |at| at.min(target))))
            }
        } else {
            (false, paint_ms)
        }
    };

    if needs_raf {
        request_raf(state);
    } else {
        schedule_timeout(state, target_ms);
    }
}

/// How long a frame the browser refused waits before it is requested again.
const REFUSED_FRAME_RETRY_MS: f64 = 1000.0;

/// Page time at which a hidden page has work, if it has any.
fn hidden_target<S>(session: &SessionState<S>, now_ms: f64) -> Option<f64> {
    if session.update_retry.waiting(now_ms) {
        return session.update_retry.at_ms;
    }
    if session.runtime.has_presentation_requests() {
        return Some(now_ms);
    }
    let remaining = session
        .runtime
        .application_deadline()?
        .saturating_sub(session.runtime_now());
    Some(now_ms + remaining.as_secs_f64() * 1000.0)
}

pub(crate) fn request_raf<S: 'static>(state: &Rc<RefCell<SessionState<S>>>) {
    let Ok(mut session) = state.try_borrow_mut() else {
        return;
    };
    if session.shutdown || !session.visible || session.raf_id.is_some() {
        return;
    }
    if let Some(retry) = session.frame_refused_until
        && performance_now(&session.window) < retry
    {
        drop(session);
        schedule_timeout(state, Some(retry));
        return;
    }
    session.frame_refused_until = None;
    session.cancel_timeout();
    let weak: Weak<RefCell<SessionState<S>>> = Rc::downgrade(state);
    let closure = Closure::once(move |_timestamp: f64| {
        let Some(state) = weak.upgrade() else { return };
        if let Ok(mut session) = state.try_borrow_mut() {
            session.raf_id = None;
            session.raf_closure = None;
        }
        step_frame(&state);
    });
    let requested = session
        .window
        .request_animation_frame(closure.as_ref().unchecked_ref());
    match requested {
        Ok(id) => {
            session.raf_id = Some(id);
            session.raf_closure = Some(closure);
        }
        Err(error) => {
            log_error("requestAnimationFrame", &format!("{error:?}"));
            let retry = performance_now(&session.window) + REFUSED_FRAME_RETRY_MS;
            session.frame_refused_until = Some(retry);
            drop(session);
            schedule_timeout(state, Some(retry));
        }
    }
}

/// Arms the timer for page time `target_ms`, or stops it when there is nothing
/// to wait for.
fn schedule_timeout<S: 'static>(state: &Rc<RefCell<SessionState<S>>>, target_ms: Option<f64>) {
    let Ok(mut session) = state.try_borrow_mut() else {
        return;
    };
    if session.shutdown || session.raf_id.is_some() {
        return;
    }
    let Some(target_ms) = target_ms else {
        session.cancel_timeout();
        return;
    };
    // Keep an already-armed timer if it fires at or before the newly requested deadline.
    if let Some(existing) = session.timeout_target_ms
        && existing <= target_ms + 1.0
    {
        return;
    }
    session.cancel_timeout();
    let delay_ms = (target_ms - performance_now(&session.window))
        .ceil()
        .clamp(1.0, f64::from(i32::MAX)) as i32;
    let weak: Weak<RefCell<SessionState<S>>> = Rc::downgrade(state);
    let closure = Closure::once(move || {
        let Some(state) = weak.upgrade() else { return };
        if let Ok(mut session) = state.try_borrow_mut() {
            session.timeout_id = None;
            session.timeout_target_ms = None;
            session.timeout_closure = None;
        }
        let visible = state.try_borrow().is_ok_and(|session| session.visible);
        if visible {
            request_raf(&state);
        } else {
            step_frame(&state);
        }
    });
    let armed = session
        .window
        .set_timeout_with_callback_and_timeout_and_arguments_0(
            closure.as_ref().unchecked_ref(),
            delay_ms,
        );
    match armed {
        Ok(id) => {
            session.timeout_id = Some(id);
            session.timeout_target_ms = Some(target_ms);
            session.timeout_closure = Some(closure);
        }
        Err(error) => log_error("setTimeout", &format!("{error:?}")),
    }
}
