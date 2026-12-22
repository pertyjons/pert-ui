//! WebAssembly entry point mounting [`pert_ui_gallery::MountedGallery`] inside
//! [`pert_ui_web::WebApp`].

#![deny(missing_docs, missing_debug_implementations)]

use pert_ui::host::HostIntegration;
use pert_ui::{FontData, FontSource};
use pert_ui_gallery::MountedGallery;
use pert_ui_web::{FrameStats, RendererPreference, WebApp, WebSession};
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

/// Running web gallery session exposed to JavaScript.
#[wasm_bindgen]
#[derive(Debug)]
pub struct GalleryHandle {
    session: Option<WebSession<MountedGallery>>,
}

#[wasm_bindgen]
impl GalleryHandle {
    /// Mounts the component gallery onto `canvas` using externally fetched
    /// proportional (`sans_font`) and monospace (`mono_font`) font bytes.
    ///
    /// `renderer` may be `"auto"` (WebGPU with CPU fallback), `"webgpu"` or
    /// `"cpu"`. When `initial_page` is provided (for example `"gradients"`),
    /// that page is revealed immediately after mount.
    ///
    /// # Errors
    /// Returns a JavaScript error string if font validation, renderer
    /// initialization or mounting the gallery fails.
    pub async fn start(
        canvas: HtmlCanvasElement,
        renderer: String,
        initial_page: Option<String>,
        sans_font: Vec<u8>,
        mono_font: Vec<u8>,
        on_stats: Option<js_sys::Function>,
    ) -> Result<GalleryHandle, JsValue> {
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

        let mut app = WebApp::new("pert-ui — Component gallery (Web)", move |ui| {
            let mounted = MountedGallery::mount_with_alternate_font(ui, Some(alternate_font))?;
            if let Some(page) = initial_page.as_deref().filter(|s| !s.is_empty()) {
                let _ = mounted.open_page(ui, page)?;
            }
            Ok::<MountedGallery, pert_ui_gallery::GalleryMountError>(mounted)
        })
        .fonts(fonts)
        .renderer(preference)
        .on_frame(|_ui, gallery, delta| {
            gallery.tick_live(delta);
        })
        .has_active_work(|ui, gallery| {
            // Only keep animation frames running when a live page is BOTH
            // toggled on AND visibly subscribed (holding an active deadline).
            gallery.has_live_producer_running() && ui.application_deadline().is_some()
        });

        if let Some(callback) = on_stats {
            app = app.on_stats(move |stats: FrameStats| {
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

        let session = app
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
    pub fn open_page(&self, key: &str) -> bool {
        let Some(session) = self.session.as_ref() else {
            return false;
        };
        session
            .with_app(|ui, gallery| gallery.open_page(ui, key).unwrap_or(false))
            .unwrap_or(false)
    }

    /// Synchronizes the canvas backing buffer and runtime viewport after layout changes.
    pub fn sync_size(&self) {
        if let Some(session) = self.session.as_ref() {
            session.sync_size();
        }
    }

    /// Shuts down the gallery runtime and detaches DOM listeners.
    pub fn shutdown(&mut self) {
        if let Some(session) = self.session.take() {
            session.shutdown();
        }
    }
}
