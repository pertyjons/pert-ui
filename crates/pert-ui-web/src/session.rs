//! The mounted session, its state and its shutdown.

use crate::{
    ActiveRenderer, RendererPreference,
    app::{ActiveWorkFn, FrameHook, StatsCallback},
    clipboard::WebClipboard,
    dom::{css_cursor, performance_now},
    events::ListenerGuard,
    frame::{DprWatcher, handle_resize, request_raf, schedule_if_needed},
    ime::WebIme,
    renderer::WebPresenter,
};
use pert_ui::host::{
    CommandKeyInput, CursorIcon, DisplayList, HostIntegration, Point, Runtime, WidgetId,
};
use pert_ui::{FocusDirection, RuntimeError};
use std::{
    cell::{Cell, RefCell},
    fmt,
    rc::Rc,
    time::Duration,
};
use wasm_bindgen::closure::Closure;
use web_sys::HtmlCanvasElement;

/// Active browser session returned by [`WebApp::mount`](crate::WebApp::mount).
///
/// Dropping the session cancels pending animation frames/timers, detaches DOM
/// listeners and shuts down the underlying `Runtime`.
#[must_use = "dropping a WebSession immediately shuts down the mounted web UI"]
pub struct WebSession<S: 'static> {
    pub(crate) active_renderer: Rc<Cell<ActiveRenderer>>,
    pub(crate) state: Rc<RefCell<SessionState<S>>>,
}

impl<S: 'static> fmt::Debug for WebSession<S> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("WebSession")
            .field("renderer", &self.active_renderer())
            .finish_non_exhaustive()
    }
}

impl<S: 'static> WebSession<S> {
    /// Returns the presentation backend actively rendering this session.
    #[must_use]
    pub fn active_renderer(&self) -> ActiveRenderer {
        self.active_renderer.get()
    }

    /// Runs `f` with mutable access to the mounted [`Runtime`] and application
    /// state `S`, then schedules a frame if needed. Returns `None` if called
    /// re-entrantly while a frame or event is already executing.
    pub fn with_app<R>(&self, f: impl FnOnce(&mut Runtime, &mut S) -> R) -> Option<R> {
        let output = {
            let Ok(mut session) = self.state.try_borrow_mut() else {
                return None;
            };
            if session.shutdown {
                return None;
            }
            let SessionState {
                runtime, app_state, ..
            } = &mut *session;
            f(runtime, app_state)
        };
        schedule_if_needed(&self.state);
        Some(output)
    }

    /// Re-measures the canvas CSS bounds and `devicePixelRatio` and updates the
    /// viewport and presenter surface.
    pub fn sync_size(&self) {
        handle_resize(&self.state);
    }

    /// Requests a frame flush and paint on the next animation frame.
    pub fn request_frame(&self) {
        request_raf(&self.state);
    }

    /// Explicitly shuts down the runtime and cancels scheduled callbacks.
    pub fn shutdown(self) {
        drop(self);
    }
}

impl<S: 'static> Drop for WebSession<S> {
    fn drop(&mut self) {
        let Ok(mut session) = self.state.try_borrow_mut() else {
            return;
        };
        if session.shutdown {
            return;
        }
        session.shutdown = true;
        session.pending_scene = None;
        session.dpr_watcher = None;
        session.listeners.clear();
        if let Some(id) = session.raf_id.take() {
            let _ = session.window.cancel_animation_frame(id);
        }
        session.raf_closure = None;
        if let Some(id) = session.timeout_id.take() {
            session.window.clear_timeout_with_handle(id);
        }
        session.timeout_target_ms = None;
        session.timeout_closure = None;
        session.ime.detach();
        session.runtime.shutdown();
        let _ = session.runtime.take_shutdown_errors();
    }
}

/// When a failed update or paint is tried again.
#[derive(Default)]
pub(crate) struct FrameRetry {
    failures: u32,
    pub(crate) at_ms: Option<f64>,
}

impl FrameRetry {
    pub(crate) fn waiting(&self, now_ms: f64) -> bool {
        self.at_ms.is_some_and(|at| now_ms < at)
    }

    /// Waits 100 ms after the first failure, doubling up to 1.6 s.
    pub(crate) fn record(&mut self, succeeded: bool, now_ms: f64) {
        if succeeded {
            *self = Self::default();
        } else {
            self.at_ms = Some(now_ms + f64::from(100_u32 << self.failures.min(4)));
            self.failures += 1;
        }
    }
}

pub(crate) struct SessionState<S> {
    pub(crate) window: web_sys::Window,
    pub(crate) canvas: HtmlCanvasElement,
    pub(crate) runtime: Runtime,
    pub(crate) app_state: S,
    pub(crate) presenter: WebPresenter,
    pub(crate) preference: RendererPreference,
    pub(crate) active_renderer: Rc<Cell<ActiveRenderer>>,
    pub(crate) clipboard: WebClipboard,
    pub(crate) ime: WebIme,
    pub(crate) is_mac: bool,
    pub(crate) pointer_captured: Rc<Cell<bool>>,
    /// The DOM `buttons` bits whose press the runtime received, all of the
    /// pointer in `gesture`.
    pub(crate) held_buttons: u16,
    /// The DOM pointer whose buttons are held. The runtime knows one pointer,
    /// so the others are ignored meanwhile.
    pub(crate) gesture: Option<i32>,
    /// The last press of each key the browser has not reported released.
    pub(crate) held_keys: Vec<CommandKeyInput>,
    /// The widget to focus when the page has focus again, and whether it could
    /// take focus when it lost it.
    pub(crate) restore_focus: Option<(WidgetId, bool)>,
    pub(crate) update_retry: FrameRetry,
    pub(crate) paint_retry: FrameRetry,
    /// Whether a held V was left to the browser's `paste` event, which ended it.
    pub(crate) pasted_key: bool,
    pub(crate) on_frame: Option<FrameHook<S>>,
    pub(crate) has_active_work: Option<ActiveWorkFn<S>>,
    pub(crate) on_stats: Rc<RefCell<Option<StatsCallback>>>,
    /// Page time at runtime time zero.
    pub(crate) start_ms: Cell<f64>,
    pub(crate) last_tick_ms: f64,
    pub(crate) last_pointer: Point,
    pub(crate) last_cursor: CursorIcon,
    pub(crate) visible: bool,
    pub(crate) pending_scene: Option<DisplayList>,
    pub(crate) raf_id: Option<i32>,
    pub(crate) raf_closure: Option<Closure<dyn FnMut(f64)>>,
    pub(crate) timeout_id: Option<i32>,
    pub(crate) timeout_target_ms: Option<f64>,
    pub(crate) timeout_closure: Option<Closure<dyn FnMut()>>,
    pub(crate) dpr_watcher: Option<DprWatcher>,
    pub(crate) listeners: Vec<ListenerGuard>,
    pub(crate) shutdown: bool,
}

impl<S> SessionState<S> {
    pub(crate) fn runtime_now(&self) -> Duration {
        let page_ms = performance_now(&self.window);
        let runtime = self.runtime.now();
        let elapsed = (page_ms - self.start_ms.get()).max(0.0) / 1000.0;
        let elapsed = Duration::try_from_secs_f64(elapsed).unwrap_or(runtime);
        if runtime > elapsed {
            // The application flushed ahead of this clock, which goes on from
            // there, so that timers keep their length.
            self.start_ms.set(page_ms - runtime.as_secs_f64() * 1000.0);
            return runtime;
        }
        elapsed
    }

    /// Forgets the held buttons after the runtime's input was cancelled; what
    /// the browser still reports of them starts nothing.
    pub(crate) fn end_gesture(&mut self) {
        self.pointer_captured.set(false);
        self.held_buttons = 0;
        self.gesture = None;
    }

    /// Clears the runtime's focus and the input the browser no longer reports,
    /// remembering the focused widget.
    pub(crate) fn release_focus(&mut self) {
        self.ime.reset();
        self.end_gesture();
        // The page and its element both report one loss; the first counts.
        if let Some(id) = self.runtime.focused() {
            let focusable = self.runtime.can_focus(&id).unwrap_or(false);
            self.restore_focus = Some((id, focusable));
        }
        self.runtime.clear_focus();
    }

    /// Focuses the remembered widget, or the next one when it no longer takes
    /// focus, unless the application focused another meanwhile.
    pub(crate) fn restore_focus(&mut self) -> Result<(), RuntimeError> {
        if self.restore_focus.is_none() {
            return Ok(());
        }
        let now = self.runtime_now();
        self.runtime.flush_windows(now)?;
        let Some((id, focusable)) = self.restore_focus.take() else {
            return Ok(());
        };
        if self.runtime.focused().is_some() {
            return Ok(());
        }
        let refused = focusable && !self.runtime.can_focus(&id).unwrap_or(false);
        if !refused {
            match self.runtime.focus(&id) {
                Err(
                    RuntimeError::Hidden | RuntimeError::Unmounted | RuntimeError::ModalBlocked,
                ) => {}
                result => return result,
            }
        }
        self.runtime.focus_next(FocusDirection::Forward)
    }

    pub(crate) fn sync_cursor(&mut self) {
        let icon = self.runtime.cursor_icon();
        if icon == self.last_cursor {
            return;
        }
        self.last_cursor = icon;
        let _ = self.canvas.style().set_property("cursor", css_cursor(icon));
    }

    pub(crate) fn sync_ime(&mut self) -> crate::ime::FocusMove {
        self.ime.reconcile(&mut self.runtime, &self.canvas)
    }
}
