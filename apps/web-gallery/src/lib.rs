//! WebAssembly entry point mounting the component gallery and all interactive
//! `pert-ui` example applications inside [`pert_ui_web::WebApp`].

#![deny(missing_docs, missing_debug_implementations)]

use pert_ui::host::HostIntegration;
use pert_ui::{FontData, FontSource, Runtime, RuntimeError};
use pert_ui_example_diagram_editor::MountedDiagramEditor;
use pert_ui_example_interval_editor::MountedIntervalEditor;
use pert_ui_example_inventory::MountedInventory;
use pert_ui_example_live_mixer::MountedLiveMixer;
use pert_ui_example_log_explorer::MountedLogExplorer;
use pert_ui_example_plot_records::MountedPlotRecords;
use pert_ui_example_text_editor::MountedTextEditor;
use pert_ui_example_tone_curve::MountedToneCurve;
use pert_ui_gallery::{GalleryMountError, MountedGallery};
use pert_ui_web::{FrameStats, RendererPreference, WebApp, WebSession};
use std::{fmt, time::Duration};
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AppKind {
    Gallery,
    IntervalEditor,
    DiagramEditor,
    TextEditor,
    ToneCurve,
    PlotRecords,
    Inventory,
    LiveMixer,
    LogExplorer,
}

impl AppKind {
    fn parse(raw: Option<&str>) -> Result<Self, String> {
        match raw.unwrap_or("").trim().to_ascii_lowercase().as_str() {
            "" | "gallery" => Ok(Self::Gallery),
            "interval-editor" => Ok(Self::IntervalEditor),
            "diagram-editor" => Ok(Self::DiagramEditor),
            "text-editor" => Ok(Self::TextEditor),
            "tone-curve" => Ok(Self::ToneCurve),
            "plot-records" => Ok(Self::PlotRecords),
            "inventory" => Ok(Self::Inventory),
            "live-mixer" => Ok(Self::LiveMixer),
            "log-explorer" => Ok(Self::LogExplorer),
            other => Err(format!("Unknown showcase application '{other}'")),
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Gallery => "pert-ui — Component gallery (Web)",
            Self::IntervalEditor => "pert-ui — Interval editor (Web)",
            Self::DiagramEditor => "pert-ui — Diagram editor (Web)",
            Self::TextEditor => "pert-ui — Text editor (Web)",
            Self::ToneCurve => "pert-ui — Tone curve (Web)",
            Self::PlotRecords => "pert-ui — Plot records (Web)",
            Self::Inventory => "pert-ui — Inventory table (Web)",
            Self::LiveMixer => "pert-ui — Live mixer (Web)",
            Self::LogExplorer => "pert-ui — Log explorer (Web)",
        }
    }
}

#[derive(Debug)]
#[expect(
    dead_code,
    reason = "mounted handles are retained for the lifetime of the WebSession"
)]
enum ShowcaseApp {
    Gallery(MountedGallery),
    IntervalEditor(MountedIntervalEditor),
    DiagramEditor(MountedDiagramEditor),
    TextEditor(MountedTextEditor),
    ToneCurve(MountedToneCurve),
    PlotRecords(MountedPlotRecords),
    Inventory(MountedInventory),
    LiveMixer(MountedLiveMixer),
    LogExplorer(MountedLogExplorer),
}

impl ShowcaseApp {
    fn tick(&self, delta: Duration) {
        match self {
            Self::Gallery(gallery) => gallery.tick_live(delta),
            Self::LiveMixer(mixer) => mixer.tick(delta),
            Self::LogExplorer(explorer) => explorer.tick(delta),
            Self::IntervalEditor(_)
            | Self::DiagramEditor(_)
            | Self::TextEditor(_)
            | Self::ToneCurve(_)
            | Self::PlotRecords(_)
            | Self::Inventory(_) => {}
        }
    }

    fn has_active_work(&self, ui: &Runtime) -> bool {
        match self {
            Self::Gallery(gallery) => {
                // Only keep animation frames running when a live page is BOTH
                // toggled on AND visibly subscribed (holding an active deadline).
                gallery.has_live_producer_running() && ui.application_deadline().is_some()
            }
            Self::LiveMixer(mixer) => mixer.is_running(),
            Self::LogExplorer(explorer) => explorer.is_tailing(),
            Self::IntervalEditor(_)
            | Self::DiagramEditor(_)
            | Self::TextEditor(_)
            | Self::ToneCurve(_)
            | Self::PlotRecords(_)
            | Self::Inventory(_) => false,
        }
    }
}

#[derive(Debug)]
enum ShowcaseMountError {
    Gallery(GalleryMountError),
    Runtime(RuntimeError),
}

impl fmt::Display for ShowcaseMountError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Gallery(error) => error.fmt(f),
            Self::Runtime(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for ShowcaseMountError {}

impl From<GalleryMountError> for ShowcaseMountError {
    fn from(error: GalleryMountError) -> Self {
        Self::Gallery(error)
    }
}

impl From<RuntimeError> for ShowcaseMountError {
    fn from(error: RuntimeError) -> Self {
        Self::Runtime(error)
    }
}

/// Running web showcase session exposed to JavaScript.
#[wasm_bindgen]
#[derive(Debug)]
pub struct GalleryHandle {
    session: Option<WebSession<ShowcaseApp>>,
}

#[wasm_bindgen]
impl GalleryHandle {
    /// Mounts the selected showcase application (`app`) onto `canvas` using
    /// externally fetched proportional (`sans_font`) and monospace
    /// (`mono_font`) font bytes.
    ///
    /// Supported `app` values: `"gallery"` (default when omitted/empty),
    /// `"interval-editor"`, `"diagram-editor"`, `"text-editor"`,
    /// `"tone-curve"`, `"plot-records"`, `"inventory"`, `"live-mixer"` and
    /// `"log-explorer"`.
    ///
    /// `renderer` may be `"auto"` (WebGPU with CPU fallback), `"webgpu"` or
    /// `"cpu"`. When `app` is `"gallery"` and `initial_page` is provided (for
    /// example `"gradients"`), that page is revealed immediately after mount.
    ///
    /// # Errors
    /// Returns a JavaScript error string if the app identifier is unknown, font
    /// validation fails, renderer initialization fails or mounting the
    /// application fails.
    pub async fn start(
        canvas: HtmlCanvasElement,
        app: Option<String>,
        renderer: String,
        initial_page: Option<String>,
        sans_font: Vec<u8>,
        mono_font: Vec<u8>,
        on_stats: Option<js_sys::Function>,
    ) -> Result<GalleryHandle, JsValue> {
        let kind = AppKind::parse(app.as_deref()).map_err(|msg| JsValue::from_str(&msg))?;
        let preference = match renderer.to_ascii_lowercase().as_str() {
            "webgpu" => RendererPreference::WebGpu,
            "cpu" => RendererPreference::Cpu,
            _ => RendererPreference::Auto,
        };
        let sans_data = FontData::from_owned(sans_font);
        let mono_data = FontData::from_owned(mono_font);
        let alternate_font = mono_data.clone();
        let fonts = FontSource::fixed(sans_data, mono_data)
            .map_err(|error| JsValue::from_str(&error.to_string()))?;
        let export_fonts = fonts.clone();

        let mut web_app = WebApp::new(
            kind.title(),
            move |ui| -> Result<ShowcaseApp, ShowcaseMountError> {
                match kind {
                    AppKind::Gallery => {
                        let mounted =
                            MountedGallery::mount_with_alternate_font(ui, Some(alternate_font))?;
                        if let Some(page) = initial_page.as_deref().filter(|s| !s.is_empty()) {
                            let _ = mounted.open_page(ui, page)?;
                        }
                        Ok(ShowcaseApp::Gallery(mounted))
                    }
                    AppKind::IntervalEditor => Ok(ShowcaseApp::IntervalEditor(
                        pert_ui_example_interval_editor::mount(ui)?,
                    )),
                    AppKind::DiagramEditor => Ok(ShowcaseApp::DiagramEditor(
                        pert_ui_example_diagram_editor::mount(ui, Some(export_fonts))?,
                    )),
                    AppKind::TextEditor => Ok(ShowcaseApp::TextEditor(
                        pert_ui_example_text_editor::mount(ui)?,
                    )),
                    AppKind::ToneCurve => Ok(ShowcaseApp::ToneCurve(
                        pert_ui_example_tone_curve::mount(ui)?,
                    )),
                    AppKind::PlotRecords => Ok(ShowcaseApp::PlotRecords(
                        pert_ui_example_plot_records::mount(ui)?,
                    )),
                    AppKind::Inventory => Ok(ShowcaseApp::Inventory(
                        pert_ui_example_inventory::mount(ui, 2_000)?,
                    )),
                    AppKind::LiveMixer => Ok(ShowcaseApp::LiveMixer(
                        pert_ui_example_live_mixer::mount(ui)?,
                    )),
                    AppKind::LogExplorer => Ok(ShowcaseApp::LogExplorer(
                        pert_ui_example_log_explorer::mount(ui)?,
                    )),
                }
            },
        )
        .fonts(fonts)
        .renderer(preference)
        .on_frame(|_ui, app, delta| {
            app.tick(delta);
        })
        .has_active_work(|ui, app| app.has_active_work(ui));

        if let Some(callback) = on_stats {
            web_app = web_app.on_stats(move |stats: FrameStats| {
                let args = js_sys::Array::new();
                args.push(&JsValue::from_str(stats.renderer.as_str()));
                args.push(&JsValue::from_f64(stats.frame_ms));
                args.push(&JsValue::from_f64(stats.render_ms));
                args.push(&JsValue::from_f64(f64::from(stats.width)));
                args.push(&JsValue::from_f64(f64::from(stats.height)));
                args.push(&JsValue::from_f64(stats.scale));
                let _ = callback.apply(&JsValue::NULL, &args);
            });
        }

        let session = web_app
            .mount(canvas)
            .await
            .map_err(|error| JsValue::from_str(&error.to_string()))?;

        Ok(GalleryHandle {
            session: Some(session),
        })
    }

    /// Name of the active backend (`"WebGPU"` or `"CPU"`).
    #[wasm_bindgen(getter)]
    pub fn active_renderer(&self) -> String {
        self.session.as_ref().map_or_else(
            || "Stopped".to_owned(),
            |s| s.active_renderer().as_str().to_owned(),
        )
    }

    /// Reveals a gallery page by its catalogue key (for example `"gradients"`).
    /// Returns `false` if another showcase application is mounted.
    pub fn open_page(&self, key: &str) -> bool {
        let Some(session) = self.session.as_ref() else {
            return false;
        };
        session
            .with_app(|ui, app| match app {
                ShowcaseApp::Gallery(gallery) => gallery.open_page(ui, key).unwrap_or(false),
                _ => false,
            })
            .unwrap_or(false)
    }

    /// Synchronizes the canvas backing buffer and runtime viewport after layout changes.
    pub fn sync_size(&self) {
        if let Some(session) = self.session.as_ref() {
            session.sync_size();
        }
    }

    /// Shuts down the active runtime and detaches DOM listeners.
    pub fn shutdown(&mut self) {
        if let Some(session) = self.session.take() {
            session.shutdown();
        }
    }
}
