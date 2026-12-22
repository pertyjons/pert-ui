//! Rendering a display list into a frame, with the coverage kept between frames.

use crate::{
    blend::{encoded, premultiplied},
    frame::{CPU_LAYER_BAND_ROWS, Frame, RenderCtx},
    gradients::{self, ShapePaint},
    prepare::{Checked, PreparedLayer, PreparedOp, check, intersect_spans, layer_rect_span},
};
use pert_ui_scene::{
    CaptureHost, CaptureRenderError, DisplayList, DrawCommand, FrameError, FrameImage,
    FrameMapping, LimitError, PreparedStroke, SceneError, ShapePrepareError, VectorRasterizer,
};

/// Maximum stacked scratch bytes held by CPU isolated layer buffers (64 MiB),
/// separate from [`FrameImage::MAX_BYTES`].
const CPU_LAYER_BUDGET: u64 = 64 * 1024 * 1024;

/// Why a scene could not be rendered.
///
/// Every refusal happens before any pixel is written, so the renderer stays
/// usable for the next scene.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum CpuRenderError {
    /// Preparing the scene's vectors failed, with the errors of
    /// [`VectorRasterizer::prepare_fills`] for a fill and of
    /// [`PreparedStroke::new`] for a stroke.
    #[error(transparent)]
    Drawing(#[from] SceneError),
    /// The viewport has no physical pixels, as a minimized window does.
    #[error("the viewport has no physical pixels")]
    EmptyViewport,
    /// The frame would hold more than [`FrameImage::MAX_BYTES`]:
    /// [`LimitError::FrameSize`] with the frame's dimensions, as every
    /// renderer reports that limit.
    #[error(transparent)]
    Limit(LimitError),
    /// The frame fits [`FrameImage::MAX_BYTES`], but the system could not
    /// allocate its pixel buffer of the bytes held here.
    #[error("the {bytes}-byte frame buffer could not be allocated")]
    AllocationFailed {
        /// The bytes the frame's pixels need.
        bytes: u64,
    },
    /// A shape command could not be prepared for the frame: its geometry
    /// lies outside the range this renderer evaluates, or it is malformed,
    /// as a border on an arc or a triangle is.
    #[error(transparent)]
    Shape(#[from] ShapePrepareError),
    /// A command names a mask, image, vector or gradient that its scene does
    /// not hold, as an ID copied from another scene would.
    #[error("a command refers to a resource missing from its scene")]
    InvalidReference,
    /// The scene uses a drawing command or sampling mode this renderer does
    /// not know, added to the runtime after it.
    #[error("the scene uses a drawing feature this renderer does not know")]
    Unsupported,
}

impl From<CpuRenderError> for CaptureRenderError {
    /// Drawing failures and a shape that cannot be prepared keep their typed
    /// cause, an oversized frame is [`CaptureRenderError::Limit`] with the same
    /// limit, an empty viewport has no surface to render and the remaining
    /// renderer diagnostics, a failed allocation included, are backend text.
    fn from(error: CpuRenderError) -> Self {
        match error {
            CpuRenderError::Drawing(error) => Self::Scene(error),
            CpuRenderError::Limit(limit) => Self::Limit(limit),
            CpuRenderError::Shape(error) => Self::Shape(error),
            CpuRenderError::EmptyViewport => Self::SurfaceUnavailable,
            error => Self::Backend(error.to_string()),
        }
    }
}

/// A retained CPU renderer of [`DisplayList`]s into [`FrameImage`]s.
///
/// It needs no window, GPU, display server or worker thread, so a test, a
/// headless tool or an inspection client can render the same scenes the
/// native renderer presents. Keep one renderer for a sequence of frames: it
/// retains the mask coverage of unchanged fills between them.
///
/// **Rendering model.** The frame has the scene's
/// [`Viewport::frame_extent`](pert_ui_scene::Viewport::frame_extent) and starts
/// as the background, premultiplied in linear light. Commands draw in order with
/// source-over blending of linear, premultiplied color, and each command's
/// result is stored as 8-bit sRGB-encoded premultiplied RGBA before the next
/// one blends, as an sRGB attachment does. A command covers the physical
/// pixels whose centers lie inside its clipped rectangle, a center on the left
/// or top edge included and one on the right or bottom edge excluded. Masks and
/// images are sampled at each pixel center through their quarter turn with
/// clamp-to-edge addressing: bilinearly for masks and linear images, and from the
/// nearest texel for nearest sampling. Image texels are decoded from sRGB to
/// linear light before they are filtered. A stroke is covered per pixel
/// center from its distance, as [`PreparedStroke`] defines, without a mask;
/// fills are drawn from the masks of [`VectorRasterizer::prepare_fills`]. The rendering contract in
/// `docs/rendering-platform.md` records these rules and the tolerances against
/// the GPU renderer.
///
/// **Resources.** A frame holds at most [`FrameImage::MAX_BYTES`]. Besides
/// vector masks and layer scratch, the renderer can retain up to 8 MiB of
/// encoded pixels for one large opaque linear gradient between frames.
///
/// ```
/// # mod pert_ui { pub use pert_ui_widgets::*; pub mod cpu { pub use pert_ui_cpu::CpuRenderer; } }
/// use pert_ui::cpu::CpuRenderer;
/// use pert_ui::{Color, Component, DrawError, Element, Painter, Rect, Runtime,
///     RuntimeError, UpdateContext, Viewport};
/// use std::time::Duration;
///
/// struct Swatch;
/// impl Component for Swatch {
///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
///         Ok(())
///     }
///     fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
///         painter.fill_rect(Rect::new(0.0, 0.0, 2.0, 1.0)?, Color::WHITE);
///         Ok(())
///     }
/// }
///
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// ui.set_viewport(Viewport::new(4.0, 2.0, 1.0)?)?;
/// ui.mount_tree(Element::new("swatch", Swatch))?;
/// ui.flush(Duration::ZERO)?;
/// let frame = CpuRenderer::new().render(&ui.paint()?)?;
/// assert_eq!((frame.width(), frame.height()), (4, 2));
/// assert_eq!(&frame.pixels()[..4], &[255, 255, 255, 255]);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Default)]
pub struct CpuRenderer {
    vectors: VectorRasterizer,
    pub(crate) gradient: gradients::FillCache,
}

impl std::fmt::Debug for CpuRenderer {
    /// Shows the renderer without its retained coverage.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CpuRenderer")
            .finish_non_exhaustive()
    }
}

impl CpuRenderer {
    /// Creates a renderer with no retained vector coverage.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Renders `scene` into a frame of its viewport's physical extent.
    ///
    /// # Errors
    /// [`CpuRenderError::EmptyViewport`] for a viewport without physical pixels,
    /// [`CpuRenderError::Limit`] with [`LimitError::FrameSize`] beyond
    /// [`FrameImage::MAX_BYTES`], [`CpuRenderError::AllocationFailed`] when the
    /// frame's pixel buffer cannot be allocated,
    /// [`CpuRenderError::Drawing`] when vector or gradient preparation fails,
    /// [`CpuRenderError::Shape`] when a shape cannot be prepared for the frame,
    /// [`CpuRenderError::InvalidReference`] for a command naming a resource its
    /// scene lacks and [`CpuRenderError::Unsupported`] for a command or sampling
    /// mode this renderer does not know. The retained vector coverage then stays
    /// as the last successful scene left it.
    pub fn render(&mut self, scene: &DisplayList) -> Result<FrameImage, CpuRenderError> {
        self.render_frame(scene, false)
    }

    /// Renders `scene` as an opaque native surface shows it: the frame is
    /// cleared with the background's RGB at full alpha instead of
    /// premultiplied by its alpha, so every pixel is opaque. This is what a
    /// window presents; [`Self::render`] is what a capture keeps.
    ///
    /// ```
    /// # mod pert_ui { pub use pert_ui_widgets::*; pub mod cpu { pub use pert_ui_cpu::CpuRenderer; } }
    /// use pert_ui::cpu::CpuRenderer;
    /// use pert_ui::{Runtime, Viewport};
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.set_viewport(Viewport::new(4.0, 4.0, 1.0)?)?;
    /// let frame = CpuRenderer::new().render_opaque(&ui.paint()?)?;
    /// assert!(frame.pixels().chunks(4).all(|pixel| pixel[3] == 255));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    /// As for [`Self::render`].
    pub fn render_opaque(&mut self, scene: &DisplayList) -> Result<FrameImage, CpuRenderError> {
        self.render_frame(scene, true)
    }

    fn render_frame(
        &mut self,
        scene: &DisplayList,
        opaque: bool,
    ) -> Result<FrameImage, CpuRenderError> {
        let viewport = scene.viewport();
        let extent = viewport.frame_extent();
        let (width, height) = (extent.width(), extent.height());
        if width == 0 || height == 0 || viewport.width() <= 0.0 || viewport.height() <= 0.0 {
            return Err(CpuRenderError::EmptyViewport);
        }
        let bytes = u64::from(width)
            .checked_mul(u64::from(height))
            .and_then(|pixels| pixels.checked_mul(4))
            .filter(|bytes| *bytes <= FrameImage::MAX_BYTES as u64)
            .ok_or(CpuRenderError::Limit(LimitError::FrameSize {
                width,
                height,
            }))?;
        let mapping = FrameMapping::new(width, height, viewport)
            .map_err(|_| CpuRenderError::EmptyViewport)?;
        // Validate every command before allocating the frame. Shapes, shadows,
        // and layer clips are validated by preparing them, and layer nesting /
        // depth / scratch budget are checked up front.
        let scale_x = f64::from(width) / f64::from(viewport.width());
        let scale_y = f64::from(height) / f64::from(viewport.height());
        let mut shapes = Vec::new();
        let mut shadows = Vec::new();
        let mut layers = Vec::new();
        let mut depth: u32 = 0;
        let mut active_scratch: u64 = 0;
        let mut scratch_stack: Vec<u64> = Vec::new();
        let mut span_stack: Vec<[u32; 4]> = vec![[0, 0, width, height]];
        for command in scene.commands() {
            match check(scene, command, &mapping)? {
                Checked::Other => {}
                Checked::Shape(shape) => shapes.push(shape),
                Checked::Shadow(shadow) => shadows.push(shadow),
                Checked::PushLayer {
                    bounds,
                    clip,
                    clip_empty,
                    opacity,
                } => {
                    depth = depth.saturating_add(1);
                    if depth > DisplayList::MAX_LAYER_DEPTH {
                        return Err(CpuRenderError::Limit(LimitError::LayerDepth {
                            depth,
                            max: DisplayList::MAX_LAYER_DEPTH,
                        }));
                    }
                    let parent_span = *span_stack.last().unwrap_or(&[0, 0, width, height]);
                    let raw_span = if opacity.is_transparent() || clip_empty {
                        None
                    } else if let Some(prepared) = &clip {
                        let s = prepared.span();
                        intersect_spans(parent_span, s)
                    } else {
                        layer_rect_span(bounds, scale_x, scale_y, width, height)
                            .and_then(|s| intersect_spans(parent_span, s))
                    };
                    let layer_bytes = raw_span.map_or(0, |[x0, y0, x1, y1]| {
                        let w = u64::from(x1 - x0);
                        let h = u64::from(y1 - y0).min(CPU_LAYER_BAND_ROWS as u64);
                        w.saturating_mul(h).saturating_mul(4)
                    });
                    active_scratch = active_scratch.saturating_add(layer_bytes);
                    if active_scratch > CPU_LAYER_BUDGET {
                        return Err(CpuRenderError::Limit(LimitError::LayerBudget {
                            bytes: active_scratch,
                            max: CPU_LAYER_BUDGET,
                        }));
                    }
                    scratch_stack.push(layer_bytes);
                    span_stack.push(raw_span.unwrap_or([0, 0, 0, 0]));
                    layers.push(PreparedLayer {
                        span: raw_span,
                        clip,
                        opacity,
                    });
                }
                Checked::PopLayer => {
                    if depth == 0 {
                        return Err(CpuRenderError::Drawing(SceneError::InvalidLayer));
                    }
                    depth -= 1;
                    span_stack.pop();
                    if let Some(bytes) = scratch_stack.pop() {
                        active_scratch = active_scratch.saturating_sub(bytes);
                    }
                }
            }
        }
        if depth != 0 {
            return Err(CpuRenderError::Drawing(SceneError::InvalidLayer));
        }
        let scene = self.vectors.prepare_fills(scene)?;
        // Build an indexed operation stream parallel to `scene.commands()` so
        // band-striped layer execution can revisit a command slice cleanly.
        let mut shapes_iter = shapes.into_iter();
        let mut shadows_iter = shadows.into_iter();
        let mut layers_iter = layers.into_iter();
        let mut ops = Vec::with_capacity(scene.len());
        let mut open_layers: Vec<usize> = Vec::new();
        let mut largest_fill = None;
        for command in scene.commands() {
            let op = match *command {
                DrawCommand::DrawVector {
                    vector,
                    origin,
                    scale,
                    paint,
                    clip,
                } => {
                    let vector = scene
                        .vector(vector)
                        .ok_or(CpuRenderError::InvalidReference)?;
                    let paint = ShapePaint::new(&scene, Some(paint), &mapping)?;
                    PreparedOp::Stroke(if !paint.visible() {
                        None
                    } else {
                        PreparedStroke::new(vector, origin, scale, clip, &mapping)?
                            .map(|stroke| (stroke, paint))
                    })
                }
                DrawCommand::DrawShape { .. } => {
                    let shape = shapes_iter.next().flatten();
                    if open_layers.is_empty()
                        && let Some((shape, fill, _)) = shape
                        && let Some(area) = gradients::cache_area(&scene, &shape, fill)
                        && largest_fill.is_none_or(|(_, size)| area > size)
                    {
                        largest_fill = Some((ops.len(), area));
                    }
                    PreparedOp::Shape(shape)
                }
                DrawCommand::DrawShadow {
                    caster:
                        pert_ui_scene::ShadowCaster::Shape { .. }
                        | pert_ui_scene::ShadowCaster::InnerShape { .. },
                    ..
                } => PreparedOp::Shadow(shadows_iter.next().flatten()),
                // Lowering turned every coverage shadow into masks.
                DrawCommand::DrawShadow { .. } => return Err(CpuRenderError::Unsupported),
                DrawCommand::PushLayer { .. } => {
                    let layer = layers_iter
                        .next()
                        .ok_or(CpuRenderError::Drawing(SceneError::InvalidLayer))?;
                    open_layers.push(ops.len());
                    PreparedOp::PushLayer {
                        pop_index: 0,
                        layer,
                    }
                }
                DrawCommand::PopLayer => {
                    let push_idx = open_layers
                        .pop()
                        .ok_or(CpuRenderError::Drawing(SceneError::InvalidLayer))?;
                    let pop_idx = ops.len();
                    if let PreparedOp::PushLayer { pop_index, .. } = &mut ops[push_idx] {
                        *pop_index = pop_idx;
                    }
                    PreparedOp::PopLayer
                }
                _ => PreparedOp::Other,
            };
            ops.push(op);
        }
        if !open_layers.is_empty() {
            return Err(CpuRenderError::Drawing(SceneError::InvalidLayer));
        }
        let background = scene.background();
        let clear = encoded(if opaque {
            [background.red(), background.green(), background.blue(), 1.0]
        } else {
            premultiplied(background)
        });
        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(bytes as usize)
            .map_err(|_| CpuRenderError::AllocationFailed { bytes })?;
        // One row of the clear color, copied to the others.
        let row = width as usize * 4;
        pixels.extend(std::iter::repeat_n(clear, width as usize).flatten());
        for _ in 1..height {
            pixels.extend_from_within(..row);
        }
        let mut frame = Frame {
            pixels,
            origin: [0, 0],
            width: width as usize,
            height: height as usize,
            frame_width: width as usize,
            frame_height: height as usize,
            scale_x: f64::from(width) / f64::from(viewport.width()),
            scale_y: f64::from(height) / f64::from(viewport.height()),
            logical: (f64::from(viewport.width()), f64::from(viewport.height())),
        };
        let ctx = RenderCtx {
            scene: &scene,
            ops: &ops,
            mapping: &mapping,
        };
        let mut scratch = Vec::new();
        if largest_fill.is_none() {
            self.gradient = gradients::FillCache::default();
        }
        let cache = largest_fill.map(|(index, _)| (index, &mut self.gradient));
        frame.execute_range(&ctx, 0..ops.len(), 0, &mut scratch, cache)?;
        FrameImage::new(width, height, frame.pixels).map_err(|error| match error {
            FrameError::Limit(limit) => CpuRenderError::Limit(limit),
            // The buffer has exactly the size its dimensions need.
            _ => CpuRenderError::Unsupported,
        })
    }

    /// Completes every capture job `host` lists with a frame rendered here,
    /// or with the error that prevented it, and returns how many it completed.
    ///
    /// This makes the renderer the runtime's capture host: declare it once with
    /// `Runtime::set_capture_support` and call this after each flush, as a
    /// native host does after each frame. Window, component, path and region
    /// requests, including those an `InspectionClient` sends from another
    /// thread, are answered with real pixels and no display or GPU.
    ///
    /// ```
    /// # mod pert_ui { pub use pert_ui_widgets::*; pub mod cpu { pub use pert_ui_cpu::CpuRenderer; } }
    /// use pert_ui::cpu::CpuRenderer;
    /// use pert_ui::{
    ///     CaptureRequest, CaptureTarget, Element, FontData, FontSource, Label, Runtime, Viewport,
    ///     WaitError,
    /// };
    /// use std::time::Duration;
    ///
    /// let fonts = FontSource::fixed(
    ///     FontData::from_static(pert_ui_noto::SANS),
    ///     FontData::from_static(pert_ui_noto::SANS_MONO),
    /// )?;
    /// let mut ui = Runtime::with_fonts(fonts);
    /// ui.set_viewport(Viewport::new(200.0, 80.0, 2.0)?)?;
    /// ui.mount_tree(Element::new("title", Label::new("Mixer")))?;
    /// ui.flush(Duration::ZERO)?;
    /// ui.set_capture_support(true);
    /// let pending = ui.request_capture(CaptureRequest::new(CaptureTarget::Path(vec!["title".into()])));
    /// ui.flush(Duration::ZERO)?;
    /// assert!(matches!(pending.try_reply(), Err(WaitError::Timeout))); // queued, not served
    /// let mut renderer = CpuRenderer::new();
    /// assert_eq!(renderer.serve_captures(&mut ui), 1);
    /// let capture = pending.try_reply()?.value?; // answered by `serve_captures`
    /// assert_eq!(capture.scale, 2.0);
    /// assert!(capture.image.encode_png().starts_with(b"\x89PNG"));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn serve_captures<H: CaptureHost>(&mut self, host: &mut H) -> usize {
        let mut completed = 0;
        for job in host.pending_captures() {
            let frame = host.capture_scene(&job).and_then(|scene| {
                self.render(&scene)
                    .map_err(|error| H::Error::from(CaptureRenderError::from(error)))
            });
            if host.complete_capture(&job, frame) {
                completed += 1;
            }
        }
        completed
    }
}
