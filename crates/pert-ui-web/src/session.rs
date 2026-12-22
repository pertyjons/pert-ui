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
use pert_ui::host::{CursorIcon, DisplayList, HostIntegration, Point, Runtime};
use std::{
    cell::{Cell, RefCell},
    fmt,
    rc::Rc,
    time::Duration,
};
use wasm_bindgen::closure::Closure;
use web_sys::{HtmlCanvasElement, HtmlElement};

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
    pub(crate) on_frame: Option<FrameHook<S>>,
    pub(crate) has_active_work: Option<ActiveWorkFn<S>>,
    pub(crate) on_stats: Rc<RefCell<Option<StatsCallback>>>,
    pub(crate) start_ms: f64,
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
        let elapsed_ms = (performance_now(&self.window) - self.start_ms).max(0.0);
        Duration::from_secs_f64(elapsed_ms / 1000.0)
    }

    pub(crate) fn sync_cursor(&mut self) {
        let icon = self.runtime.cursor_icon();
        if icon == self.last_cursor {
            return;
        }
        self.last_cursor = icon;
        let _ = self.canvas.style().set_property("cursor", css_cursor(icon));
    }

    pub(crate) fn sync_ime(&mut self) -> Option<HtmlElement> {
        self.ime.reconcile(&mut self.runtime, &self.canvas)
    }
}
