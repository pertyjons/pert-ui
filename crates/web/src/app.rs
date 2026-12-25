//! The builder that mounts an application on a canvas, and its options.

use crate::{
    WebAppError, WebSession,
    clipboard::WebClipboard,
    dom::{apply_canvas_buffer_size, measure_canvas, performance_now},
    events::attach_listeners,
    frame::{arm_dpr_watcher, step_frame},
    ime::WebIme,
    keyboard,
    renderer::{MIN_DEVICE_SIDE, WebPresenter},
    session::{FrameRetry, SessionState},
    wake::deliver_wakes,
};
use pert_ui::host::{CursorIcon, FontSource, HostIntegration, Point, Runtime};
use std::{
    cell::{Cell, RefCell},
    fmt,
    rc::Rc,
    time::Duration,
};
use web_sys::HtmlCanvasElement;

/// Requested presentation backend for a [`WebApp`].
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum RendererPreference {
    /// Prefer hardware WebGPU when available, falling back to CPU rendering.
    #[default]
    Auto,
    /// Require hardware WebGPU and fail if unavailable.
    WebGpu,
    /// Always present with `pert-ui-cpu` over Canvas 2D.
    Cpu,
}

/// Presentation backend actively drawing frames for a mounted [`WebSession`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ActiveRenderer {
    /// Hardware WebGPU via `pert-ui-wgpu`.
    WebGpu,
    /// Software CPU rendering via `pert-ui-cpu` and Canvas 2D.
    Cpu,
}

impl ActiveRenderer {
    /// Short human-readable label for status badges (`"WebGPU"` or `"CPU"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::WebGpu => "WebGPU",
            Self::Cpu => "CPU",
        }
    }
}

/// Timing and surface metrics reported after each presented frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameStats {
    /// Active backend that rendered this frame.
    pub renderer: ActiveRenderer,
    /// Total frame duration (flush + paint + present) in milliseconds.
    pub frame_ms: f64,
    /// Time spent inside the renderer's `present` call in milliseconds.
    pub render_ms: f64,
    /// Physical canvas width in pixels.
    pub width: u32,
    /// Physical canvas height in pixels.
    pub height: u32,
    /// Physical pixels per logical pixel (`devicePixelRatio`).
    pub scale: f64,
}

type InitFn<S> = Box<dyn FnOnce(&mut Runtime) -> Result<S, String>>;
pub(crate) type FrameHook<S> = Box<dyn FnMut(&mut Runtime, &mut S, Duration)>;
pub(crate) type ActiveWorkFn<S> = Box<dyn Fn(&Runtime, &S) -> bool>;
pub(crate) type StatsCallback = Box<dyn FnMut(FrameStats)>;

/// Builder for mounting a `pert-ui` application inside a browser `<canvas>`.
pub struct WebApp<S> {
    title: String,
    fonts: FontSource,
    renderer: RendererPreference,
    initialize: InitFn<S>,
    on_frame: Option<FrameHook<S>>,
    has_active_work: Option<ActiveWorkFn<S>>,
    on_stats: Option<StatsCallback>,
}

impl<S> fmt::Debug for WebApp<S> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("WebApp")
            .field("title", &self.title)
            .field("renderer", &self.renderer)
            .finish_non_exhaustive()
    }
}

impl<S: 'static> WebApp<S> {
    /// Creates a new web application with `title` and an initializer that
    /// mounts the root UI tree into `Runtime` and returns application state `S`.
    #[must_use]
    pub fn new<E>(
        title: impl Into<String>,
        initialize: impl FnOnce(&mut Runtime) -> Result<S, E> + 'static,
    ) -> Self
    where
        E: fmt::Display,
    {
        Self {
            title: title.into(),
            fonts: FontSource::none(),
            renderer: RendererPreference::Auto,
            initialize: Box::new(move |ui| initialize(ui).map_err(|error| error.to_string())),
            on_frame: None,
            has_active_work: None,
            on_stats: None,
        }
    }

    /// Sets the explicit [`FontSource`] used by the runtime (typically bundled
    /// or fetched font bytes such as Noto Sans / Noto Sans Mono).
    #[must_use]
    pub fn fonts(mut self, fonts: FontSource) -> Self {
        self.fonts = fonts;
        self
    }

    /// Selects the preferred presentation backend ([`RendererPreference::Auto`]
    /// by default).
    #[must_use]
    pub fn renderer(mut self, preference: RendererPreference) -> Self {
        self.renderer = preference;
        self
    }

    /// Registers a hook invoked before each flush with the elapsed time since
    /// the previous frame, at most 250 ms also after an idle or hidden time, for
    /// single-threaded synthetic producers. It does not
    /// run while the page is hidden; an
    /// [interval](pert_ui::Runtime::start_interval) does.
    #[must_use]
    pub fn on_frame(mut self, hook: impl FnMut(&mut Runtime, &mut S, Duration) + 'static) -> Self {
        self.on_frame = Some(Box::new(hook));
        self
    }

    /// Supplies a predicate indicating whether external single-threaded work
    /// (such as a running synthetic live producer) needs animation frames while
    /// the browser tab is visible. Receives both `&Runtime` and `&S` so the
    /// predicate can check `ui.application_deadline().is_some()` and stay idle
    /// when live views are hidden.
    #[must_use]
    pub fn has_active_work(mut self, predicate: impl Fn(&Runtime, &S) -> bool + 'static) -> Self {
        self.has_active_work = Some(Box::new(predicate));
        self
    }

    /// Receives [`FrameStats`] whenever a frame is rendered and presented.
    ///
    /// Invoked after the host releases its internal runtime borrow, so the
    /// callback may safely query the [`WebSession`].
    #[must_use]
    pub fn on_stats(mut self, callback: impl FnMut(FrameStats) + 'static) -> Self {
        self.on_stats = Some(Box::new(callback));
        self
    }

    /// Initializes the renderer, mounts the UI tree into `canvas`, attaches
    /// browser input, IME, clipboard paste and DPI listeners, and draws the
    /// first frame.
    ///
    /// Note: in [`RendererPreference::Auto`], if WebGPU initialization fails
    /// after locking the canvas context type — or if the WebGPU device is later
    /// lost — the host replaces `canvas` in its parent DOM node with a fresh
    /// clone before acquiring a Canvas 2D context for the CPU fallback.
    ///
    /// # Errors
    /// Returns [`WebAppError`] if the browser environment, renderer
    /// initialization, application mounting or initial render fails.
    pub async fn mount(self, canvas: HtmlCanvasElement) -> Result<WebSession<S>, WebAppError> {
        let window = web_sys::window()
            .ok_or_else(|| WebAppError::Environment("window is unavailable".to_owned()))?;
        let is_mac = keyboard::is_macos_browser(&window);
        if let Some(document) = window.document() {
            document.set_title(&self.title);
        }
        let (_, initial_extent) = measure_canvas(&window, &canvas, MIN_DEVICE_SIDE)?;
        apply_canvas_buffer_size(&canvas, initial_extent);

        let (mut presenter, canvas) =
            WebPresenter::new(canvas, initial_extent, self.renderer).await?;

        // Re-check visibility and size AFTER awaiting async WebGPU setup so a
        // tab transition or layout change during initialization is not missed.
        let visible = window.document().is_none_or(|doc| !doc.hidden());
        let (viewport, extent) = measure_canvas(&window, &canvas, presenter.max_side())?;
        apply_canvas_buffer_size(&canvas, extent);
        if extent != initial_extent {
            presenter.resize(extent)?;
        }
        let _ = canvas.set_attribute("tabindex", "0");
        let _ = canvas.focus();

        let active_renderer = Rc::new(Cell::new(presenter.kind()));
        let clipboard = WebClipboard::new();
        let mut runtime = Runtime::with_fonts(self.fonts);
        runtime.set_clipboard(clipboard.clone())?;
        runtime.set_viewport(viewport)?;
        if !visible {
            runtime.set_window_visible(false)?;
        }
        let app_state = (self.initialize)(&mut runtime).map_err(WebAppError::Initialization)?;

        let ime = WebIme::new(&window, &canvas);
        let ime_element = ime.element().cloned();
        let now_ms = performance_now(&window);
        let on_stats = Rc::new(RefCell::new(self.on_stats));
        let pointer_captured = Rc::new(Cell::new(false));
        let state = Rc::new(RefCell::new(SessionState {
            window: window.clone(),
            canvas: canvas.clone(),
            runtime,
            app_state,
            presenter,
            preference: self.renderer,
            active_renderer: active_renderer.clone(),
            clipboard,
            ime,
            is_mac,
            pointer_captured: pointer_captured.clone(),
            held_buttons: 0,
            gesture: None,
            held_keys: Vec::new(),
            restore_focus: None,
            update_retry: FrameRetry::default(),
            frame_refused_until: None,
            paint_retry: FrameRetry::default(),
            pasted_key: false,
            on_frame: self.on_frame,
            has_active_work: self.has_active_work,
            on_stats,
            start_ms: Cell::new(now_ms),
            last_tick_ms: now_ms,
            last_pointer: Point::new(0.0, 0.0)
                .map_err(|error| WebAppError::Viewport(error.to_string()))?,
            last_cursor: CursorIcon::Default,
            visible,
            pending_scene: None,
            raf_id: None,
            raf_closure: None,
            timeout_id: None,
            timeout_target_ms: None,
            timeout_closure: None,
            dpr_watcher: None,
            listeners: Vec::new(),
            shutdown: false,
            wake: None,
        }));
        let wake = deliver_wakes(&state.borrow().runtime, Rc::downgrade(&state));
        state.borrow_mut().wake = Some(wake);

        let listeners = attach_listeners(
            &canvas,
            ime_element.as_ref(),
            &window,
            &pointer_captured,
            &state,
        )?;
        state.borrow_mut().listeners = listeners;
        arm_dpr_watcher(&state);
        // Perform the initial flush and paint synchronously before returning.
        step_frame(&state);

        Ok(WebSession {
            active_renderer,
            state,
        })
    }
}
