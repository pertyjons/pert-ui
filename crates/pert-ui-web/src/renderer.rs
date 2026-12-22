//! Presentation backend for `pert-ui-web`: hardware WebGPU (`pert-ui-wgpu`)
//! with automatic fallback to CPU rendering (`pert-ui-cpu` + Canvas 2D).

use crate::{ActiveRenderer, RendererPreference, WebAppError};
use pert_ui::cpu::CpuRenderer;
use pert_ui::host::{DisplayList, PhysicalExtent};
use pert_ui_wgpu::{Frame, Notice};
use wasm_bindgen::{Clamped, JsCast, JsValue};
use web_sys::{CanvasRenderingContext2d, HtmlCanvasElement, ImageData, console};

/// Result of presenting one frame.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PresentOutcome {
    /// A frame was rendered and presented.
    Presented,
    /// The surface should be retried on the next animation frame.
    Retry,
    /// The surface was lost and needs recreation before retrying.
    Recreate,
    /// The surface is occluded or zero-sized; nothing was drawn.
    Occluded,
}

/// Active presenter bound to one `<canvas>` element.
pub(crate) enum WebPresenter {
    /// Hardware WebGPU renderer (`pert-ui-wgpu`).
    WebGpu {
        renderer: Box<pert_ui_wgpu::Renderer>,
    },
    /// Software CPU renderer (`pert-ui-cpu`) blitted to Canvas 2D.
    Cpu {
        renderer: Box<CpuRenderer>,
        context: CanvasRenderingContext2d,
    },
}

impl WebPresenter {
    /// Creates a presenter for `canvas` following `preference`.
    ///
    /// In [`RendererPreference::Auto`], tries WebGPU first when
    /// `navigator.gpu` is present. If WebGPU initialization fails after
    /// touching the canvas context, replaces the canvas element in the DOM with
    /// a fresh clone before acquiring a Canvas 2D context so the CPU fallback
    /// always succeeds.
    pub(crate) async fn new(
        canvas: HtmlCanvasElement,
        extent: PhysicalExtent,
        preference: RendererPreference,
    ) -> Result<(Self, HtmlCanvasElement), WebAppError> {
        let try_webgpu = match preference {
            RendererPreference::WebGpu => true,
            RendererPreference::Auto => browser_has_webgpu(),
            RendererPreference::Cpu => false,
        };
        if try_webgpu {
            match init_webgpu(canvas.clone(), extent).await {
                Ok(renderer) => return Ok((Self::WebGpu { renderer }, canvas)),
                Err(webgpu_error) => {
                    if preference == RendererPreference::WebGpu {
                        return Err(webgpu_error);
                    }
                    console::warn_1(&JsValue::from_str(&format!(
                        "pert-ui-web: WebGPU unavailable ({webgpu_error}); falling back to CPU rendering"
                    )));
                    // WebGPU may have locked the canvas context type; swap in a fresh
                    // clone before requesting a 2D context for the CPU fallback.
                    let fresh = replace_canvas(&canvas).unwrap_or(canvas);
                    let cpu = init_cpu(&fresh)?;
                    return Ok((cpu, fresh));
                }
            }
        }
        let cpu = init_cpu(&canvas)?;
        Ok((cpu, canvas))
    }

    /// Which backend is presenting frames.
    pub(crate) fn kind(&self) -> ActiveRenderer {
        match self {
            Self::WebGpu { .. } => ActiveRenderer::WebGpu,
            Self::Cpu { .. } => ActiveRenderer::Cpu,
        }
    }

    /// Resizes the presenter to `extent` in physical pixels.
    pub(crate) fn resize(&mut self, extent: PhysicalExtent) -> Result<(), WebAppError> {
        match self {
            Self::WebGpu { renderer } => renderer
                .resize(extent)
                .map_err(|error| WebAppError::Renderer(error.to_string())),
            Self::Cpu { .. } => Ok(()),
        }
    }

    /// Recreates a lost WebGPU surface on `canvas`.
    pub(crate) fn recreate(&mut self, canvas: HtmlCanvasElement) -> Result<(), WebAppError> {
        match self {
            Self::WebGpu { renderer } => renderer
                .recreate(wgpu::SurfaceTarget::Canvas(canvas))
                .map_err(|error| WebAppError::Renderer(error.to_string())),
            Self::Cpu { .. } => Ok(()),
        }
    }

    /// Renders and presents `scene` onto the canvas.
    pub(crate) fn present(&mut self, scene: DisplayList) -> Result<PresentOutcome, WebAppError> {
        match self {
            Self::WebGpu { renderer } => {
                let frame = renderer
                    .render(scene, || {})
                    .map_err(|error| WebAppError::Renderer(error.to_string()))?;
                Ok(match frame {
                    Frame::Presented => PresentOutcome::Presented,
                    Frame::Retry => PresentOutcome::Retry,
                    Frame::Recreate => PresentOutcome::Recreate,
                    Frame::Occluded => PresentOutcome::Occluded,
                })
            }
            Self::Cpu { renderer, context } => {
                let frame = renderer
                    .render_opaque(&scene)
                    .map_err(|error| WebAppError::Renderer(error.to_string()))?;
                let image = ImageData::new_with_u8_clamped_array_and_sh(
                    Clamped(frame.pixels()),
                    frame.width(),
                    frame.height(),
                )
                .map_err(|error| WebAppError::Renderer(format!("{error:?}")))?;
                context
                    .put_image_data(&image, 0.0, 0.0)
                    .map_err(|error| WebAppError::Renderer(format!("{error:?}")))?;
                Ok(PresentOutcome::Presented)
            }
        }
    }
}

fn browser_has_webgpu() -> bool {
    let Some(window) = web_sys::window() else {
        return false;
    };
    let navigator = window.navigator();
    match js_sys::Reflect::get(&navigator, &"gpu".into()) {
        Ok(value) => !value.is_undefined() && !value.is_null(),
        Err(_) => false,
    }
}

async fn init_webgpu(
    canvas: HtmlCanvasElement,
    extent: PhysicalExtent,
) -> Result<Box<pert_ui_wgpu::Renderer>, WebAppError> {
    let target = wgpu::SurfaceTarget::Canvas(canvas);
    let renderer = pert_ui_wgpu::Renderer::new_web(target, extent, |notice| match notice {
        Notice::Lost(message) => {
            console::error_1(&JsValue::from_str(&format!(
                "pert-ui-web: WebGPU device lost: {message}"
            )));
        }
        Notice::Error(message) => {
            console::error_1(&JsValue::from_str(&format!(
                "pert-ui-web: WebGPU uncaptured error: {message}"
            )));
        }
    })
    .await
    .map_err(|error| WebAppError::Renderer(error.to_string()))?;
    Ok(Box::new(renderer))
}

fn init_cpu(canvas: &HtmlCanvasElement) -> Result<WebPresenter, WebAppError> {
    let context = canvas
        .get_context("2d")
        .map_err(|error| WebAppError::Renderer(format!("failed to acquire 2d context: {error:?}")))?
        .ok_or_else(|| WebAppError::Renderer("canvas returned no 2d rendering context".to_owned()))?
        .dyn_into::<CanvasRenderingContext2d>()
        .map_err(|_| {
            WebAppError::Renderer("canvas context is not CanvasRenderingContext2d".to_owned())
        })?;
    Ok(WebPresenter::Cpu {
        renderer: Box::new(CpuRenderer::new()),
        context,
    })
}

/// Replaces `canvas` in its parent node with a shallow clone so a new rendering
/// context type (2D) can be acquired after a failed WebGPU attempt.
fn replace_canvas(canvas: &HtmlCanvasElement) -> Option<HtmlCanvasElement> {
    let parent = canvas.parent_node()?;
    let cloned = canvas
        .clone_node()
        .ok()?
        .dyn_into::<HtmlCanvasElement>()
        .ok()?;
    parent.replace_child(&cloned, canvas).ok()?;
    Some(cloned)
}
