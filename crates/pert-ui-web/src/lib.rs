//! Reusable WebAssembly browser host for `pert-ui`.
//!
//! `pert-ui-web` drives a [`pert_ui::Runtime`] through
//! [`pert_ui::host::HostIntegration`], presenting frames with hardware WebGPU
//! ([`pert_ui_wgpu`]) when available and falling back to CPU rendering
//! ([`pert_ui::cpu::CpuRenderer`] + Canvas 2D) otherwise.
//!
//! Applications supply their UI tree, fonts and optional per-frame hooks via
//! [`WebApp`], mirroring the desktop `pert_ui::App` builder pattern.

#![forbid(unsafe_code)]
#![deny(missing_docs, missing_debug_implementations)]

mod clipboard;
mod ime;
mod keyboard;
mod renderer;

use clipboard::WebClipboard;
use ime::WebIme;
use pert_ui::host::{
    CommandKey, CommandKeyInput, CursorIcon, DisplayList, FontSource, FrameImage, HostIntegration,
    KeyAction, KeyCode, Modifiers, PhysicalExtent, Point, PointerButton, PointerEvent, PointerKind,
    PresentationAction, PresentationStatus, Runtime, Viewport, WindowError,
};
use renderer::{PresentOutcome, WebPresenter};
use std::{
    cell::{Cell, RefCell},
    fmt,
    rc::{Rc, Weak},
    time::Duration,
};
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use web_sys::{
    ClipboardEvent, CompositionEvent, EventTarget, FocusEvent, HtmlCanvasElement, HtmlElement,
    InputEvent, KeyboardEvent, MediaQueryList, PointerEvent as DomPointerEvent, WheelEvent,
    console,
};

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

/// Errors produced while starting or running a [`WebApp`].
#[derive(Clone, Debug, thiserror::Error)]
pub enum WebAppError {
    /// Browser window or performance clock is unavailable.
    #[error("browser environment unavailable: {0}")]
    Environment(String),
    /// Application initialization callback returned an error.
    #[error("application initialization failed: {0}")]
    Initialization(String),
    /// Runtime error while mounting, flushing, painting or delivering input.
    #[error(transparent)]
    Runtime(#[from] pert_ui::RuntimeError),
    /// Presentation backend failed to initialize, resize or render.
    #[error("renderer error: {0}")]
    Renderer(String),
    /// Viewport geometry was invalid.
    #[error("invalid viewport: {0}")]
    Viewport(String),
}

type InitFn<S> = Box<dyn FnOnce(&mut Runtime) -> Result<S, String>>;
type FrameHook<S> = Box<dyn FnMut(&mut Runtime, &mut S, Duration)>;
type ActiveWorkFn<S> = Box<dyn Fn(&Runtime, &S) -> bool>;
type StatsCallback = Box<dyn FnMut(FrameStats)>;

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
    /// the previous frame, for single-threaded synthetic producers or timers.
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
        let (_, initial_extent) = measure_canvas(&window, &canvas)?;
        apply_canvas_buffer_size(&canvas, initial_extent);

        let (mut presenter, canvas) =
            WebPresenter::new(canvas, initial_extent, self.renderer).await?;

        // Re-check visibility and size AFTER awaiting async WebGPU setup so a
        // tab transition or layout change during initialization is not missed.
        let visible = window.document().is_none_or(|doc| !doc.hidden());
        let (viewport, extent) = measure_canvas(&window, &canvas)?;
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
            on_frame: self.on_frame,
            has_active_work: self.has_active_work,
            on_stats,
            start_ms: now_ms,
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
        }));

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

/// Active browser session returned by [`WebApp::mount`].
///
/// Dropping the session cancels pending animation frames/timers, detaches DOM
/// listeners and shuts down the underlying `Runtime`.
#[must_use = "dropping a WebSession immediately shuts down the mounted web UI"]
pub struct WebSession<S: 'static> {
    active_renderer: Rc<Cell<ActiveRenderer>>,
    state: Rc<RefCell<SessionState<S>>>,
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

struct SessionState<S> {
    window: web_sys::Window,
    canvas: HtmlCanvasElement,
    runtime: Runtime,
    app_state: S,
    presenter: WebPresenter,
    preference: RendererPreference,
    active_renderer: Rc<Cell<ActiveRenderer>>,
    clipboard: WebClipboard,
    ime: WebIme,
    is_mac: bool,
    pointer_captured: Rc<Cell<bool>>,
    on_frame: Option<FrameHook<S>>,
    has_active_work: Option<ActiveWorkFn<S>>,
    on_stats: Rc<RefCell<Option<StatsCallback>>>,
    start_ms: f64,
    last_tick_ms: f64,
    last_pointer: Point,
    last_cursor: CursorIcon,
    visible: bool,
    pending_scene: Option<DisplayList>,
    raf_id: Option<i32>,
    raf_closure: Option<Closure<dyn FnMut(f64)>>,
    timeout_id: Option<i32>,
    timeout_target_ms: Option<f64>,
    timeout_closure: Option<Closure<dyn FnMut()>>,
    dpr_watcher: Option<DprWatcher>,
    listeners: Vec<ListenerGuard>,
    shutdown: bool,
}

impl<S> SessionState<S> {
    fn runtime_now(&self) -> Duration {
        let elapsed_ms = (performance_now(&self.window) - self.start_ms).max(0.0);
        Duration::from_secs_f64(elapsed_ms / 1000.0)
    }

    fn sync_cursor(&mut self) {
        let icon = self.runtime.cursor_icon();
        if icon == self.last_cursor {
            return;
        }
        self.last_cursor = icon;
        let _ = self.canvas.style().set_property("cursor", css_cursor(icon));
    }

    fn sync_ime(&mut self) -> Option<HtmlElement> {
        self.ime.reconcile(&mut self.runtime, &self.canvas)
    }
}

/// Watches `window.matchMedia("(resolution: {dpr}dppx)")` for monitor DPI and
/// browser-zoom changes.
struct DprWatcher {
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

fn arm_dpr_watcher<S: 'static>(state: &Rc<RefCell<SessionState<S>>>) {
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

/// Owns one DOM event listener and removes it when dropped.
struct ListenerGuard {
    target: EventTarget,
    event_type: &'static str,
    _drop_handle: Box<dyn std::any::Any>,
    function: js_sys::Function,
}

impl Drop for ListenerGuard {
    fn drop(&mut self) {
        let _ = self
            .target
            .remove_event_listener_with_callback(self.event_type, &self.function);
    }
}

fn add_listener<E>(
    target: &EventTarget,
    event_type: &'static str,
    mut handler: impl FnMut(E) + 'static,
) -> Result<ListenerGuard, WebAppError>
where
    E: wasm_bindgen::convert::FromWasmAbi + 'static,
{
    let closure = Closure::wrap(Box::new(move |event: E| handler(event)) as Box<dyn FnMut(E)>);
    let function: js_sys::Function = closure.as_ref().unchecked_ref::<js_sys::Function>().clone();
    target
        .add_event_listener_with_callback(event_type, &function)
        .map_err(|error| {
            WebAppError::Environment(format!("failed to attach {event_type}: {error:?}"))
        })?;
    Ok(ListenerGuard {
        target: target.clone(),
        event_type,
        _drop_handle: Box::new(closure),
        function,
    })
}

fn attach_listeners<S: 'static>(
    canvas: &HtmlCanvasElement,
    ime_input: Option<&web_sys::HtmlTextAreaElement>,
    window: &web_sys::Window,
    pointer_captured: &Rc<Cell<bool>>,
    state: &Rc<RefCell<SessionState<S>>>,
) -> Result<Vec<ListenerGuard>, WebAppError> {
    let canvas_target: EventTarget = canvas.clone().into();
    let window_target: EventTarget = window.clone().into();
    let mut guards = Vec::new();

    // Pointer move
    {
        let weak = Rc::downgrade(state);
        guards.push(add_listener::<DomPointerEvent>(
            &canvas_target,
            "pointermove",
            move |event| {
                let Some(state) = weak.upgrade() else { return };
                on_pointer_move(&state, &event);
            },
        )?);
    }

    // Pointer down
    {
        let weak = Rc::downgrade(state);
        let canvas = canvas.clone();
        let captured = pointer_captured.clone();
        guards.push(add_listener::<DomPointerEvent>(
            &canvas_target,
            "pointerdown",
            move |event| {
                let Some(state) = weak.upgrade() else { return };
                on_pointer_button(&state, &canvas, &captured, &event, true);
            },
        )?);
    }

    // Pointer up
    {
        let weak = Rc::downgrade(state);
        let canvas = canvas.clone();
        let captured = pointer_captured.clone();
        guards.push(add_listener::<DomPointerEvent>(
            &canvas_target,
            "pointerup",
            move |event| {
                let Some(state) = weak.upgrade() else { return };
                on_pointer_button(&state, &canvas, &captured, &event, false);
            },
        )?);
    }

    // Pointer leave
    {
        let weak = Rc::downgrade(state);
        guards.push(add_listener::<DomPointerEvent>(
            &canvas_target,
            "pointerleave",
            move |event| {
                if !event.is_primary() {
                    return;
                }
                let Some(state) = weak.upgrade() else { return };
                on_pointer_leave(&state);
            },
        )?);
    }

    // Pointer cancel aborts active gestures cleanly.
    {
        let weak = Rc::downgrade(state);
        let captured = pointer_captured.clone();
        guards.push(add_listener::<DomPointerEvent>(
            &canvas_target,
            "pointercancel",
            move |event| {
                if !event.is_primary() {
                    return;
                }
                captured.set(false);
                let Some(state) = weak.upgrade() else { return };
                cancel_session_input(&state);
            },
        )?);
    }

    // Browsers emit `lostpointercapture` after every normal `pointerup`
    // release; only cancel runtime input on UNEXPECTED capture loss while a
    // drag/press is still active.
    {
        let weak = Rc::downgrade(state);
        let captured = pointer_captured.clone();
        guards.push(add_listener::<DomPointerEvent>(
            &canvas_target,
            "lostpointercapture",
            move |event| {
                if !event.is_primary() {
                    return;
                }
                if !captured.replace(false) {
                    return;
                }
                let Some(state) = weak.upgrade() else { return };
                cancel_session_input(&state);
            },
        )?);
    }

    // Suppress browser context menu on right-click so pert-ui menus open.
    {
        guards.push(add_listener::<web_sys::MouseEvent>(
            &canvas_target,
            "contextmenu",
            move |event| {
                event.prevent_default();
            },
        )?);
    }

    // Mouse wheel / trackpad scroll & Ctrl+wheel zoom
    {
        let weak = Rc::downgrade(state);
        guards.push(add_listener::<WheelEvent>(
            &canvas_target,
            "wheel",
            move |event| {
                let Some(state) = weak.upgrade() else { return };
                on_wheel(&state, &event);
            },
        )?);
    }

    // Keyboard events on canvas AND on the hidden IME textarea so shortcuts and
    // navigation work regardless of which element currently holds DOM focus.
    let mut key_targets = vec![canvas_target.clone()];
    if let Some(input) = ime_input {
        key_targets.push(input.clone().into());
    }
    for target in &key_targets {
        let weak_down = Rc::downgrade(state);
        guards.push(add_listener::<KeyboardEvent>(
            target,
            "keydown",
            move |event| {
                let Some(state) = weak_down.upgrade() else {
                    return;
                };
                on_key(&state, &event, true);
            },
        )?);
        let weak_up = Rc::downgrade(state);
        guards.push(add_listener::<KeyboardEvent>(
            target,
            "keyup",
            move |event| {
                let Some(state) = weak_up.upgrade() else {
                    return;
                };
                on_key(&state, &event, false);
            },
        )?);
    }

    // External clipboard paste via browser `paste` event on window when focus
    // is inside the canvas or hidden IME textarea.
    {
        let weak = Rc::downgrade(state);
        let canvas_node: web_sys::Node = canvas.clone().into();
        let ime_node: Option<web_sys::Node> = ime_input.map(|el| el.clone().into());
        guards.push(add_listener::<ClipboardEvent>(
            &window_target,
            "paste",
            move |event| {
                let Some(state) = weak.upgrade() else { return };
                on_paste(&state, &canvas_node, ime_node.as_ref(), &event);
            },
        )?);
    }

    // Hidden IME textarea composition and mobile fallback input listeners.
    if let Some(input) = ime_input {
        let ime_target: EventTarget = input.clone().into();
        {
            let weak = Rc::downgrade(state);
            guards.push(add_listener::<CompositionEvent>(
                &ime_target,
                "compositionstart",
                move |_event| {
                    let Some(state) = weak.upgrade() else { return };
                    on_composition_start(&state);
                },
            )?);
        }
        {
            let weak = Rc::downgrade(state);
            guards.push(add_listener::<CompositionEvent>(
                &ime_target,
                "compositionupdate",
                move |event| {
                    let Some(state) = weak.upgrade() else { return };
                    on_composition_update(&state, &event.data().unwrap_or_default());
                },
            )?);
        }
        {
            let weak = Rc::downgrade(state);
            guards.push(add_listener::<CompositionEvent>(
                &ime_target,
                "compositionend",
                move |event| {
                    let Some(state) = weak.upgrade() else { return };
                    on_composition_end(&state, &event.data().unwrap_or_default());
                },
            )?);
        }
        {
            let weak = Rc::downgrade(state);
            guards.push(add_listener::<InputEvent>(
                &ime_target,
                "input",
                move |_event| {
                    let Some(state) = weak.upgrade() else { return };
                    on_ime_fallback_input(&state);
                },
            )?);
        }
    }

    // Focus leaving both canvas and hidden IME textarea (or window blur) runs
    // the runtime's normal focus-loss path (`clear_focus`) so editors invoke
    // `focus_lost` and save drafts, while ignoring internal canvas <-> IME hops.
    {
        let weak = Rc::downgrade(state);
        let canvas_node: web_sys::Node = canvas.clone().into();
        let ime_node: Option<web_sys::Node> = ime_input.map(|el| el.clone().into());
        for target in &key_targets {
            let weak = weak.clone();
            let canvas_node = canvas_node.clone();
            let ime_node = ime_node.clone();
            guards.push(add_listener::<FocusEvent>(target, "blur", move |event| {
                if let Some(related) = event.related_target()
                    && let Ok(next_node) = related.dyn_into::<web_sys::Node>()
                    && (next_node.is_same_node(Some(&canvas_node))
                        || ime_node
                            .as_ref()
                            .is_some_and(|ime| next_node.is_same_node(Some(ime))))
                {
                    return;
                }
                let Some(state) = weak.upgrade() else { return };
                blur_session_focus(&state);
            })?);
        }
    }
    {
        let weak = Rc::downgrade(state);
        guards.push(add_listener::<FocusEvent>(
            &window_target,
            "blur",
            move |_event| {
                let Some(state) = weak.upgrade() else { return };
                blur_session_focus(&state);
            },
        )?);
    }

    // Window resize
    {
        let weak = Rc::downgrade(state);
        guards.push(add_listener::<web_sys::Event>(
            &window_target,
            "resize",
            move |_event| {
                let Some(state) = weak.upgrade() else { return };
                handle_resize(&state);
            },
        )?);
    }

    // Tab visibility changes pause and resume presentation work
    if let Some(document) = window.document() {
        let doc_target: EventTarget = document.clone().into();
        let weak = Rc::downgrade(state);
        guards.push(add_listener::<web_sys::Event>(
            &doc_target,
            "visibilitychange",
            move |_event| {
                let Some(state) = weak.upgrade() else { return };
                let visible = !document.hidden();
                if let Ok(mut session) = state.try_borrow_mut()
                    && !session.shutdown
                {
                    session.visible = visible;
                    if let Err(error) = session.runtime.set_window_visible(visible) {
                        log_error("set_window_visible", &error);
                    }
                }
                if visible {
                    request_raf(&state);
                }
            },
        )?);
    }

    Ok(guards)
}

fn focus_after_borrow(target: Option<HtmlElement>) {
    if let Some(element) = target {
        let _ = element.focus();
    }
}

fn blur_session_focus<S: 'static>(state: &Rc<RefCell<SessionState<S>>>) {
    {
        let Ok(mut session) = state.try_borrow_mut() else {
            return;
        };
        if session.shutdown {
            return;
        }
        session.ime.reset();
        session.pointer_captured.set(false);
        let now = session.runtime_now();
        if let Err(error) = session.runtime.flush_windows(now) {
            log_error("flush_windows (blur)", &error);
        }
        session.runtime.clear_focus();
        session.sync_cursor();
    }
    schedule_if_needed(state);
}

fn cancel_session_input<S: 'static>(state: &Rc<RefCell<SessionState<S>>>) {
    {
        let Ok(mut session) = state.try_borrow_mut() else {
            return;
        };
        if session.shutdown {
            return;
        }
        session.ime.reset();
        if let Err(error) = session.runtime.cancel_input() {
            log_error("cancel_input", &error);
        }
        session.sync_cursor();
    }
    schedule_if_needed(state);
}

fn pointer_position(canvas: &HtmlCanvasElement, event: &web_sys::MouseEvent) -> Option<Point> {
    let rect = canvas.get_bounding_client_rect();
    let x = (f64::from(event.client_x()) - rect.left()) as f32;
    let y = (f64::from(event.client_y()) - rect.top()) as f32;
    Point::new(x, y).ok()
}

fn on_pointer_move<S: 'static>(state: &Rc<RefCell<SessionState<S>>>, event: &DomPointerEvent) {
    if !event.is_primary() {
        return;
    }
    let focus_target = {
        let Ok(mut session) = state.try_borrow_mut() else {
            return;
        };
        if session.shutdown {
            return;
        }
        let now = session.runtime_now();
        if let Err(error) = session.runtime.flush_windows(now) {
            log_error("flush_windows (pointermove)", &error);
        }
        let is_mac = session.is_mac;
        let mouse: &web_sys::MouseEvent = event.as_ref();
        if let Err(error) = session
            .runtime
            .native_modifiers(keyboard::pointer_modifiers(mouse, is_mac))
        {
            log_error("native_modifiers", &error);
        }
        let Some(pos) = pointer_position(&session.canvas, mouse) else {
            return;
        };
        session.last_pointer = pos;
        if let Err(error) = session
            .runtime
            .pointer_input(PointerEvent::new(pos, PointerKind::Move))
        {
            log_error("pointer_input (move)", &error);
        }
        session.sync_cursor();
        session.sync_ime()
    };
    focus_after_borrow(focus_target);
    schedule_if_needed(state);
}

fn on_pointer_button<S: 'static>(
    state: &Rc<RefCell<SessionState<S>>>,
    canvas: &HtmlCanvasElement,
    pointer_captured: &Rc<Cell<bool>>,
    event: &DomPointerEvent,
    pressed: bool,
) {
    if !event.is_primary() {
        return;
    }
    // Check whether the hidden IME textarea currently owns DOM focus without
    // holding a mutable borrow across DOM focus/capture calls.
    let ime_focused = state
        .try_borrow()
        .is_ok_and(|session| session.ime.has_dom_focus());
    if pressed {
        if !ime_focused {
            let _ = canvas.focus();
        }
        if canvas.set_pointer_capture(event.pointer_id()).is_ok() {
            pointer_captured.set(true);
        }
    } else if event.buttons() == 0 {
        // Clear before releasing so the resulting `lostpointercapture` event
        // is recognized as expected rather than an unexpected interruption.
        pointer_captured.set(false);
        let _ = canvas.release_pointer_capture(event.pointer_id());
    }
    let focus_target = {
        let Ok(mut session) = state.try_borrow_mut() else {
            return;
        };
        if session.shutdown {
            return;
        }
        let now = session.runtime_now();
        if let Err(error) = session.runtime.flush_windows(now) {
            log_error("flush_windows (pointerbutton)", &error);
        }
        let is_mac = session.is_mac;
        let mouse: &web_sys::MouseEvent = event.as_ref();
        if let Err(error) = session
            .runtime
            .native_modifiers(keyboard::pointer_modifiers(mouse, is_mac))
        {
            log_error("native_modifiers", &error);
        }
        let pos = pointer_position(&session.canvas, mouse).unwrap_or(session.last_pointer);
        session.last_pointer = pos;
        let button = match mouse.button() {
            0 => PointerButton::Primary,
            1 => PointerButton::Middle,
            2 => PointerButton::Secondary,
            3 => PointerButton::Back,
            4 => PointerButton::Forward,
            other => PointerButton::Other(other.max(0) as u16),
        };
        let kind = if pressed {
            PointerKind::Press(button)
        } else {
            PointerKind::Release(button)
        };
        if let Err(error) = session.runtime.pointer_input(PointerEvent::new(pos, kind)) {
            log_error("pointer_input", &error);
        }
        session.sync_cursor();
        session.sync_ime()
    };
    focus_after_borrow(focus_target);
    schedule_if_needed(state);
}

fn on_pointer_leave<S: 'static>(state: &Rc<RefCell<SessionState<S>>>) {
    {
        let Ok(mut session) = state.try_borrow_mut() else {
            return;
        };
        if session.shutdown {
            return;
        }
        let now = session.runtime_now();
        if let Err(error) = session.runtime.flush_windows(now) {
            log_error("flush_windows (pointerleave)", &error);
        }
        let pos = session.last_pointer;
        if let Err(error) = session
            .runtime
            .pointer_input(PointerEvent::new(pos, PointerKind::Leave))
        {
            log_error("pointer_input (leave)", &error);
        }
        session.sync_cursor();
    }
    schedule_if_needed(state);
}

fn on_wheel<S: 'static>(state: &Rc<RefCell<SessionState<S>>>, event: &WheelEvent) {
    event.prevent_default();
    {
        let Ok(mut session) = state.try_borrow_mut() else {
            return;
        };
        if session.shutdown {
            return;
        }
        let now = session.runtime_now();
        if let Err(error) = session.runtime.flush_windows(now) {
            log_error("flush_windows (wheel)", &error);
        }
        let is_mac = session.is_mac;
        let mouse: &web_sys::MouseEvent = event.as_ref();
        if let Err(error) = session
            .runtime
            .native_modifiers(keyboard::pointer_modifiers(mouse, is_mac))
        {
            log_error("native_modifiers", &error);
        }
        let pos = pointer_position(&session.canvas, mouse).unwrap_or(session.last_pointer);
        session.last_pointer = pos;
        let factor = match event.delta_mode() {
            1 => 40.0,
            2 => 400.0,
            _ => 1.0,
        };
        let dx = (event.delta_x() * factor) as f32;
        let dy = (event.delta_y() * factor) as f32;
        if let Ok(delta) = Point::new(dx, dy)
            && let Err(error) = session
                .runtime
                .pointer_input(PointerEvent::new(pos, PointerKind::Scroll(delta)))
        {
            log_error("pointer_input (scroll)", &error);
        }
        session.sync_cursor();
    }
    schedule_if_needed(state);
}

fn on_key<S: 'static>(state: &Rc<RefCell<SessionState<S>>>, event: &KeyboardEvent, pressed: bool) {
    let focus_target = {
        let Ok(mut session) = state.try_borrow_mut() else {
            return;
        };
        if session.shutdown {
            return;
        }
        let is_mac = session.is_mac;
        // Let the browser's `paste` event handle Primary+V so external system
        // clipboard contents are loaded into `WebClipboard` before dispatch.
        if pressed && !session.ime.composing && keyboard::is_primary_paste(event, is_mac) {
            return;
        }
        if pressed && !session.ime.composing && keyboard::should_prevent_default(event, is_mac) {
            event.prevent_default();
        }
        let now = session.runtime_now();
        if let Err(error) = session.runtime.flush_windows(now) {
            log_error("flush_windows (key)", &error);
        }
        let mods = keyboard::modifiers(event, is_mac);
        if let Err(error) = session.runtime.native_modifiers(mods) {
            log_error("native_modifiers", &error);
        }
        let action = if pressed {
            if event.repeat() {
                KeyAction::Repeat
            } else {
                KeyAction::Press
            }
        } else {
            KeyAction::Release
        };
        let input = keyboard::command_input(event, action, mods, session.ime.composing);
        session.ime.keydown_delivered_text = false;
        match session.runtime.command_key_input(input) {
            Ok(dispatch) => {
                if let Some(text) =
                    keyboard::admitted_text(&dispatch, pressed, session.ime.composing, event)
                {
                    session.ime.keydown_delivered_text = true;
                    if let Err(error) = session.runtime.text_input(&text) {
                        log_error("text_input", &error);
                    }
                }
            }
            Err(error) => log_error("command_key_input", &error),
        }
        session.sync_cursor();
        session.sync_ime()
    };
    focus_after_borrow(focus_target);
    schedule_if_needed(state);
}

fn on_paste<S: 'static>(
    state: &Rc<RefCell<SessionState<S>>>,
    canvas_node: &web_sys::Node,
    ime_node: Option<&web_sys::Node>,
    event: &ClipboardEvent,
) {
    // Only intercept paste when DOM focus belongs to this web session.
    let active_in_session = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.active_element())
        .is_some_and(|active| {
            active.is_same_node(Some(canvas_node))
                || ime_node.is_some_and(|ime| active.is_same_node(Some(ime)))
        });
    if !active_in_session {
        return;
    }
    event.prevent_default();
    let pasted = event
        .clipboard_data()
        .and_then(|data| data.get_data("text/plain").ok())
        .filter(|text| !text.is_empty());
    let focus_target = {
        let Ok(mut session) = state.try_borrow_mut() else {
            return;
        };
        if session.shutdown {
            return;
        }
        if let Some(text) = pasted {
            session.clipboard.set_from_paste(text);
        }
        let now = session.runtime_now();
        if let Err(error) = session.runtime.flush_windows(now) {
            log_error("flush_windows (paste)", &error);
        }
        // Synthesize `Primary+V` press+release so every focused widget
        // (TextField, TextArea, Document, Table, etc.) runs its own paste path.
        let prev_mods = session.runtime.keyboard().modifiers();
        let paste_mods = Modifiers {
            control: true,
            ..Modifiers::default()
        };
        if let Err(error) = session.runtime.native_modifiers(paste_mods) {
            log_error("native_modifiers (paste)", &error);
        }
        let press = CommandKeyInput {
            physical: KeyCode::KeyV,
            action: KeyAction::Press,
            base: Some(CommandKey::Character('v')),
            logical: Some(CommandKey::Character('v')),
            has_text: false,
            composing: false,
        };
        let release = CommandKeyInput {
            action: KeyAction::Release,
            ..press
        };
        if let Err(error) = session.runtime.command_key_input(press) {
            log_error("command_key_input (paste press)", &error);
        }
        if let Err(error) = session.runtime.command_key_input(release) {
            log_error("command_key_input (paste release)", &error);
        }
        if let Err(error) = session.runtime.native_modifiers(prev_mods) {
            log_error("native_modifiers (paste restore)", &error);
        }
        session.sync_cursor();
        session.sync_ime()
    };
    focus_after_borrow(focus_target);
    schedule_if_needed(state);
}

fn on_composition_start<S: 'static>(state: &Rc<RefCell<SessionState<S>>>) {
    if let Ok(mut session) = state.try_borrow_mut()
        && !session.shutdown
    {
        let SessionState { runtime, ime, .. } = &mut *session;
        ime.composition_start(runtime);
    }
}

fn on_composition_update<S: 'static>(state: &Rc<RefCell<SessionState<S>>>, data: &str) {
    {
        let Ok(mut session) = state.try_borrow_mut() else {
            return;
        };
        if session.shutdown {
            return;
        }
        let now = session.runtime_now();
        if let Err(error) = session.runtime.flush_windows(now) {
            log_error("flush_windows (compositionupdate)", &error);
        }
        let SessionState { runtime, ime, .. } = &mut *session;
        if let Err(error) = ime.composition_update(runtime, data) {
            log_error("ime.composition_update", &error);
        }
    }
    schedule_if_needed(state);
}

fn on_composition_end<S: 'static>(state: &Rc<RefCell<SessionState<S>>>, data: &str) {
    let focus_target = {
        let Ok(mut session) = state.try_borrow_mut() else {
            return;
        };
        if session.shutdown {
            return;
        }
        let now = session.runtime_now();
        if let Err(error) = session.runtime.flush_windows(now) {
            log_error("flush_windows (compositionend)", &error);
        }
        let SessionState { runtime, ime, .. } = &mut *session;
        if let Err(error) = ime.composition_end(runtime, data) {
            log_error("ime.composition_end", &error);
        }
        session.sync_ime()
    };
    focus_after_borrow(focus_target);
    schedule_if_needed(state);
}

fn on_ime_fallback_input<S: 'static>(state: &Rc<RefCell<SessionState<S>>>) {
    let focus_target = {
        let Ok(mut session) = state.try_borrow_mut() else {
            return;
        };
        if session.shutdown {
            return;
        }
        let now = session.runtime_now();
        if let Err(error) = session.runtime.flush_windows(now) {
            log_error("flush_windows (input)", &error);
        }
        let SessionState { runtime, ime, .. } = &mut *session;
        if let Err(error) = ime.fallback_input(runtime) {
            log_error("ime.fallback_input", &error);
        }
        session.sync_ime()
    };
    focus_after_borrow(focus_target);
    schedule_if_needed(state);
}

fn handle_resize<S: 'static>(state: &Rc<RefCell<SessionState<S>>>) {
    {
        let Ok(mut session) = state.try_borrow_mut() else {
            return;
        };
        if session.shutdown {
            return;
        }
        let Ok((viewport, extent)) = measure_canvas(&session.window, &session.canvas) else {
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

fn step_frame<S: 'static>(state: &Rc<RefCell<SessionState<S>>>) {
    let mut emitted_stats: Option<(Rc<RefCell<Option<StatsCallback>>>, FrameStats)> = None;
    let mut retry_next_frame = false;
    let mut lost_scene: Option<DisplayList> = None;

    let focus_target = {
        let Ok(mut session) = state.try_borrow_mut() else {
            return;
        };
        if session.shutdown || !session.visible {
            return;
        }
        let frame_start = performance_now(&session.window);
        let delta_ms = (frame_start - session.last_tick_ms).clamp(0.0, 250.0);
        session.last_tick_ms = frame_start;
        let delta = Duration::from_secs_f64(delta_ms / 1000.0);
        let now = session.runtime_now();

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

        if let Err(error) = session.runtime.flush_windows(now) {
            log_error("flush_windows", &error);
        }
        if handle_presentation_requests(&mut session)
            && let Err(error) = session.runtime.flush_windows(now)
        {
            log_error("flush_windows (post-presentation)", &error);
        }
        session.sync_cursor();
        let focus_target = session.sync_ime();

        let scene = if session.runtime.needs_paint() {
            session.pending_scene = None;
            match session.runtime.paint() {
                Ok(scene) => Some(scene),
                Err(error) => {
                    log_error("paint", &error);
                    None
                }
            }
        } else {
            session.pending_scene.take()
        };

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

    if let Some(scene) = lost_scene
        && recover_with_cpu_fallback(state, scene)
    {
        retry_next_frame = true;
    }

    focus_after_borrow(focus_target);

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

fn schedule_if_needed<S: 'static>(state: &Rc<RefCell<SessionState<S>>>) {
    let (needs_raf, target_ms) = {
        let Ok(session) = state.try_borrow() else {
            return;
        };
        if session.shutdown || !session.visible {
            return;
        }
        let external_active = session
            .has_active_work
            .as_ref()
            .is_some_and(|predicate| predicate(&session.runtime, &session.app_state));
        if session.runtime.needs_paint()
            || session.pending_scene.is_some()
            || session.runtime.has_command_requests()
            || session.runtime.has_presentation_requests()
            || external_active
        {
            (true, None)
        } else if let Some(deadline) = session.runtime.application_deadline() {
            let now = session.runtime_now();
            if deadline <= now {
                (true, None)
            } else {
                let remaining = deadline.saturating_sub(now);
                let target = performance_now(&session.window) + remaining.as_secs_f64() * 1000.0;
                (false, Some(target))
            }
        } else {
            (false, None)
        }
    };

    if needs_raf {
        request_raf(state);
    } else if let Some(target) = target_ms {
        schedule_timeout(state, target);
    }
}

fn request_raf<S: 'static>(state: &Rc<RefCell<SessionState<S>>>) {
    let Ok(mut session) = state.try_borrow_mut() else {
        return;
    };
    if session.shutdown || !session.visible || session.raf_id.is_some() {
        return;
    }
    if let Some(id) = session.timeout_id.take() {
        session.window.clear_timeout_with_handle(id);
        session.timeout_target_ms = None;
        session.timeout_closure = None;
    }
    let weak: Weak<RefCell<SessionState<S>>> = Rc::downgrade(state);
    let closure = Closure::once(move |_timestamp: f64| {
        let Some(state) = weak.upgrade() else { return };
        if let Ok(mut session) = state.try_borrow_mut() {
            session.raf_id = None;
            session.raf_closure = None;
        }
        step_frame(&state);
    });
    if let Ok(id) = session
        .window
        .request_animation_frame(closure.as_ref().unchecked_ref())
    {
        session.raf_id = Some(id);
        session.raf_closure = Some(closure);
    }
}

fn schedule_timeout<S: 'static>(state: &Rc<RefCell<SessionState<S>>>, target_ms: f64) {
    let Ok(mut session) = state.try_borrow_mut() else {
        return;
    };
    if session.shutdown || !session.visible || session.raf_id.is_some() {
        return;
    }
    // Keep an already-armed timer if it fires at or before the newly requested deadline.
    if let Some(existing) = session.timeout_target_ms
        && existing <= target_ms + 1.0
    {
        return;
    }
    if let Some(id) = session.timeout_id.take() {
        session.window.clear_timeout_with_handle(id);
        session.timeout_target_ms = None;
        session.timeout_closure = None;
    }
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
        request_raf(&state);
    });
    if let Ok(id) = session
        .window
        .set_timeout_with_callback_and_timeout_and_arguments_0(
            closure.as_ref().unchecked_ref(),
            delay_ms,
        )
    {
        session.timeout_id = Some(id);
        session.timeout_target_ms = Some(target_ms);
        session.timeout_closure = Some(closure);
    }
}

fn measure_canvas(
    window: &web_sys::Window,
    canvas: &HtmlCanvasElement,
) -> Result<(Viewport, PhysicalExtent), WebAppError> {
    let rect = canvas.get_bounding_client_rect();
    let css_w = rect.width().max(1.0);
    let css_h = rect.height().max(1.0);
    let mut scale = window.device_pixel_ratio();
    if !scale.is_finite() || scale <= 0.0 {
        scale = 1.0;
    }
    // Keep the physical backing store strictly within `FrameImage::MAX_BYTES`
    // (64 MiB) so both WebGPU and CPU fallback stay within frame budgets on 4K displays.
    let mut phys_w = (css_w * scale).round().max(1.0) as u32;
    let mut phys_h = (css_h * scale).round().max(1.0) as u32;
    let max_pixels = (FrameImage::MAX_BYTES / 4) as f64;
    let pixels = f64::from(phys_w) * f64::from(phys_h);
    if pixels > max_pixels {
        let shrink = (max_pixels / pixels).sqrt();
        scale *= shrink;
        // Floor guarantees `phys_w * phys_h * 4 <= FrameImage::MAX_BYTES`.
        phys_w = (css_w * scale).floor().max(1.0) as u32;
        phys_h = (css_h * scale).floor().max(1.0) as u32;
    }
    let extent = PhysicalExtent::new(phys_w, phys_h);
    let viewport = Viewport::from_physical(extent, scale)
        .map_err(|error| WebAppError::Viewport(error.to_string()))?;
    Ok((viewport, extent))
}

fn apply_canvas_buffer_size(canvas: &HtmlCanvasElement, extent: PhysicalExtent) {
    if canvas.width() != extent.width() {
        canvas.set_width(extent.width());
    }
    if canvas.height() != extent.height() {
        canvas.set_height(extent.height());
    }
}

fn performance_now(window: &web_sys::Window) -> f64 {
    window.performance().map_or(0.0, |perf| perf.now())
}

fn log_error(stage: &str, error: &dyn fmt::Display) {
    console::error_1(&JsValue::from_str(&format!(
        "pert-ui-web ({stage}): {error}"
    )));
}

fn css_cursor(icon: CursorIcon) -> &'static str {
    match icon {
        CursorIcon::Text => "text",
        CursorIcon::Default => "default",
        CursorIcon::Pointer => "pointer",
        CursorIcon::ResizeHorizontal => "ew-resize",
        CursorIcon::ResizeVertical => "ns-resize",
        CursorIcon::ResizeDiagonal => "nwse-resize",
        CursorIcon::ResizeAntiDiagonal => "nesw-resize",
        CursorIcon::Move => "move",
        CursorIcon::Grabbing => "grabbing",
        CursorIcon::Copy => "copy",
        CursorIcon::Alias => "alias",
        CursorIcon::NoDrop => "no-drop",
        _ => "default",
    }
}
