//! Small helpers over the canvas, the clock and the console.

use crate::WebAppError;
use pert_ui::host::{CursorIcon, FrameImage, PhysicalExtent, Viewport};
use std::fmt;
use wasm_bindgen::JsValue;
use web_sys::{HtmlCanvasElement, console};

/// The canvas's viewport and backing store, scaled down as a whole when a side
/// would exceed `max_side` physical pixels or the area a frame's budget.
pub(crate) fn measure_canvas(
    window: &web_sys::Window,
    canvas: &HtmlCanvasElement,
    max_side: u32,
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
    if f64::from(phys_w) * f64::from(phys_h) > max_pixels || phys_w.max(phys_h) > max_side {
        // From the unrounded size, so that rounding down keeps both limits.
        let (exact_w, exact_h) = (css_w * scale, css_h * scale);
        scale *= (max_pixels / (exact_w * exact_h))
            .sqrt()
            .min(f64::from(max_side) / exact_w.max(exact_h))
            .min(1.0);
        phys_w = (css_w * scale).floor().max(1.0) as u32;
        phys_h = (css_h * scale).floor().max(1.0) as u32;
    }
    let extent = PhysicalExtent::new(phys_w, phys_h);
    let viewport = Viewport::from_physical(extent, scale)
        .map_err(|error| WebAppError::Viewport(error.to_string()))?;
    Ok((viewport, extent))
}

pub(crate) fn apply_canvas_buffer_size(canvas: &HtmlCanvasElement, extent: PhysicalExtent) {
    if canvas.width() != extent.width() {
        canvas.set_width(extent.width());
    }
    if canvas.height() != extent.height() {
        canvas.set_height(extent.height());
    }
}

pub(crate) fn performance_now(window: &web_sys::Window) -> f64 {
    window.performance().map_or(0.0, |perf| perf.now())
}

pub(crate) fn log_error(stage: &str, error: &dyn fmt::Display) {
    console::error_1(&JsValue::from_str(&format!(
        "pert-ui-web ({stage}): {error}"
    )));
}

pub(crate) fn css_cursor(icon: CursorIcon) -> &'static str {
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
