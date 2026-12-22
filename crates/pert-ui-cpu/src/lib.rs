#![doc = include_str!("../README.md")]

use pert_ui_scene::{
    CaptureHost, CaptureRenderError, Color, DisplayList, DrawCommand, FrameError, FrameImage,
    FrameMapping, ImageSampling, LimitError, MaskImage, Opacity, Paint, PreparedShadow,
    PreparedShape, PreparedStroke, QuarterTurn, RasterImage, SceneError, ShapeCoverage,
    ShapePrepareError, VectorRasterizer,
};

/// Maximum physical rows buffered at once for a CPU isolated layer.
const CPU_LAYER_BAND_ROWS: usize = 64;

/// Maximum stacked scratch bytes held by CPU isolated layer buffers (64 MiB),
/// separate from [`FrameImage::MAX_BYTES`].
const CPU_LAYER_BUDGET: u64 = 64 * 1024 * 1024;

mod gradients;
mod runs;
mod srgb;
use gradients::ShapePaint;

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
    gradient: gradients::FillCache,
}

impl std::fmt::Debug for CpuRenderer {
    /// Shows the renderer without its retained coverage.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CpuRenderer")
            .finish_non_exhaustive()
    }
}

/// What one command draws: a solid fill, a tinted mask or a tinted image.
enum Source<'a> {
    Fill,
    Mask(&'a MaskImage, f32),
    Image(&'a RasterImage, ImageSampling),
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

/// A shape ready to draw with its premultiplied fill and border paints, or
/// `None` for one that draws nothing.
type Shape = Option<(PreparedShape, ShapePaint, ShapePaint)>;

/// A shadow ready to draw with its premultiplied linear color, or `None` for
/// one that draws nothing.
type ShadowOp = Option<(PreparedShadow, [f32; 4])>;

/// A stroke ready to draw with its paint, or `None` for one that draws nothing.
type Stroke = Option<(PreparedStroke, ShapePaint)>;

struct PreparedLayer {
    span: Option<[u32; 4]>,
    clip: Option<PreparedShape>,
    opacity: Opacity,
}

enum PreparedOp {
    Shape(Shape),
    Shadow(ShadowOp),
    Stroke(Stroke),
    PushLayer {
        pop_index: usize,
        layer: PreparedLayer,
    },
    PopLayer,
    Other,
}

enum Checked {
    Other,
    Shape(Shape),
    Shadow(ShadowOp),
    PushLayer {
        bounds: pert_ui_scene::Rect,
        clip: Option<PreparedShape>,
        clip_empty: bool,
        opacity: Opacity,
    },
    PopLayer,
}

fn intersect_spans(a: [u32; 4], b: [u32; 4]) -> Option<[u32; 4]> {
    let x0 = a[0].max(b[0]);
    let y0 = a[1].max(b[1]);
    let x1 = a[2].min(b[2]);
    let y1 = a[3].min(b[3]);
    (x1 > x0 && y1 > y0).then_some([x0, y0, x1, y1])
}

fn layer_rect_span(
    bounds: pert_ui_scene::Rect,
    sx: f64,
    sy: f64,
    width: u32,
    height: u32,
) -> Option<[u32; 4]> {
    let [x, y, w, h] = bounds.values().map(f64::from);
    let x0 = (x * sx - 0.5).ceil().clamp(0.0, f64::from(width)) as u32;
    let x1 = ((x + w) * sx - 0.5).ceil().clamp(0.0, f64::from(width)) as u32;
    let y0 = (y * sy - 0.5).ceil().clamp(0.0, f64::from(height)) as u32;
    let y1 = ((y + h) * sy - 0.5).ceil().clamp(0.0, f64::from(height)) as u32;
    (x1 > x0 && y1 > y0).then_some([x0, y0, x1, y1])
}

/// Rejects a command this renderer cannot draw or whose resource is missing.
/// Prepares `DrawShape` and `DrawShadow` commands up front so any refusal
/// happens before pixels are written.
fn check(
    scene: &DisplayList,
    command: &DrawCommand,
    mapping: &FrameMapping,
) -> Result<Checked, CpuRenderError> {
    match command {
        DrawCommand::FillRect { .. } => Ok(()),
        DrawCommand::DrawShape {
            geometry,
            fill,
            border,
            clip,
            ..
        } => {
            let fill = ShapePaint::new(scene, *fill, mapping)?;
            let paint = ShapePaint::new(scene, border.map(|b| b.paint()), mapping)?;
            let shape = PreparedShape::new(geometry, border.as_ref(), *clip, mapping)?;
            let visible = fill.visible() || paint.visible();
            return Ok(Checked::Shape(
                shape.filter(|_| visible).map(|shape| (shape, fill, paint)),
            ));
        }
        DrawCommand::DrawShadow {
            caster,
            shadow,
            color,
            clip,
            ..
        } => {
            match *caster {
                pert_ui_scene::ShadowCaster::Shape { rect, shape, .. }
                | pert_ui_scene::ShadowCaster::InnerShape { rect, shape, .. } => {
                    if color.alpha() == 0.0 {
                        return Ok(Checked::Shadow(None));
                    }
                    let prepare =
                        if matches!(caster, pert_ui_scene::ShadowCaster::InnerShape { .. }) {
                            PreparedShadow::inner
                        } else {
                            PreparedShadow::new
                        };
                    let prepared = prepare(rect, shape, *shadow, *clip, mapping)?;
                    return Ok(Checked::Shadow(
                        prepared.map(|prepared| (prepared, premultiplied(*color))),
                    ));
                }
                // Lowered to masks with the vectors; here only checked.
                pert_ui_scene::ShadowCaster::Mask { mask, .. } => {
                    scene.mask(mask).ok_or(CpuRenderError::InvalidReference)?;
                }
                pert_ui_scene::ShadowCaster::Vector { vector, .. } => {
                    scene
                        .vector(vector)
                        .ok_or(CpuRenderError::InvalidReference)?;
                }
                _ => return Err(CpuRenderError::Unsupported),
            }
            Ok(())
        }
        DrawCommand::DrawMask {
            mask, paint, blend, ..
        } => {
            scene.mask(*mask).ok_or(CpuRenderError::InvalidReference)?;
            ShapePaint::new(scene, Some(*paint), mapping)?;
            match blend {
                pert_ui_scene::MaskBlend::Linear
                | pert_ui_scene::MaskBlend::Text
                | pert_ui_scene::MaskBlend::Squared => Ok(()),
                _ => Err(CpuRenderError::Unsupported),
            }
        }
        DrawCommand::DrawImage {
            image, sampling, ..
        } => {
            scene
                .image(*image)
                .ok_or(CpuRenderError::InvalidReference)?;
            match sampling {
                ImageSampling::Linear | ImageSampling::Nearest => Ok(()),
                _ => Err(CpuRenderError::Unsupported),
            }
        }
        DrawCommand::DrawVector { vector, paint, .. } => {
            scene
                .vector(*vector)
                .ok_or(CpuRenderError::InvalidReference)?;
            ShapePaint::new(scene, Some(*paint), mapping)?;
            Ok(())
        }
        DrawCommand::PushLayer {
            bounds,
            clip,
            opacity,
            ..
        } => {
            let (prepared, clip_empty) = match clip {
                Some(layer_clip) => {
                    let prepared = PreparedShape::new(
                        &layer_clip.as_geometry(),
                        None,
                        Some(*bounds),
                        mapping,
                    )?;
                    let empty = prepared.is_none();
                    (prepared, empty)
                }
                None => (None, false),
            };
            return Ok(Checked::PushLayer {
                bounds: *bounds,
                clip: prepared,
                clip_empty,
                opacity: *opacity,
            });
        }
        DrawCommand::PopLayer => return Ok(Checked::PopLayer),
        _ => Err(CpuRenderError::Unsupported),
    }
    .map(|()| Checked::Other)
}

/// A straight linear color premultiplied by its alpha.
fn premultiplied(color: Color) -> [f32; 4] {
    let [red, green, blue, alpha] = color.channels();
    [red * alpha, green * alpha, blue * alpha, alpha]
}

/// Linear premultiplied color stored as sRGB-encoded premultiplied bytes.
fn encoded([red, green, blue, alpha]: [f32; 4]) -> [u8; 4] {
    [
        srgb::encode(red),
        srgb::encode(green),
        srgb::encode(blue),
        srgb::alpha(alpha),
    ]
}

/// The last blend's stored bytes, source and result.
#[derive(Clone, Copy)]
struct Blend {
    stored: [u8; 4],
    source: [f32; 4],
    result: [u8; 4],
}

/// The frame (or horizontal layer band) being drawn and its logical-to-physical mapping.
struct Frame {
    pixels: Vec<u8>,
    origin: [usize; 2],
    width: usize,
    height: usize,
    frame_width: usize,
    frame_height: usize,
    scale_x: f64,
    scale_y: f64,
    logical: (f64, f64),
}

/// Shared read-only context threaded through band-striped layer execution.
struct RenderCtx<'a> {
    scene: &'a DisplayList,
    ops: &'a [PreparedOp],
    mapping: &'a FrameMapping,
}

impl Frame {
    fn band_span(&self) -> [u32; 4] {
        [
            self.origin[0] as u32,
            self.origin[1] as u32,
            (self.origin[0] + self.width) as u32,
            (self.origin[1] + self.height) as u32,
        ]
    }

    fn execute_range(
        &mut self,
        ctx: &RenderCtx<'_>,
        range: std::ops::Range<usize>,
        depth: usize,
        scratch: &mut Vec<Vec<u8>>,
        mut cache: Option<(usize, &mut gradients::FillCache)>,
    ) -> Result<(), CpuRenderError> {
        let mut idx = range.start;
        while idx < range.end {
            match &ctx.ops[idx] {
                PreparedOp::Stroke(Some((stroke, paint))) => match *paint {
                    ShapePaint::Solid(color) => self.draw_stroke(stroke, color),
                    ShapePaint::Gradient(id, params) => {
                        self.draw_gradient_stroke(ctx.scene, stroke, id, params)
                    }
                },
                PreparedOp::Shape(Some((shape, fill, border))) => match (*fill, *border) {
                    (ShapePaint::Solid(f), ShapePaint::Solid(b)) => self.draw_shape(shape, f, b),
                    (f, b) => {
                        let entry = cache
                            .take_if(|(index, ..)| *index == idx)
                            .map(|(_, cache)| cache);
                        self.draw_gradient_shape(ctx.scene, shape, f, b, entry);
                    }
                },
                PreparedOp::Shadow(Some((shadow, color))) => self.draw_shadow(shadow, *color),
                PreparedOp::PushLayer { pop_index, layer } => {
                    self.draw_layer(ctx, idx + 1..*pop_index, layer, depth, scratch)?;
                    idx = *pop_index + 1;
                    continue;
                }
                PreparedOp::Stroke(None)
                | PreparedOp::Shape(None)
                | PreparedOp::Shadow(None)
                | PreparedOp::PopLayer => {}
                PreparedOp::Other => {
                    self.draw(ctx.scene, &ctx.scene.commands()[idx], ctx.mapping)?;
                }
            }
            idx += 1;
        }
        Ok(())
    }

    fn draw_layer(
        &mut self,
        ctx: &RenderCtx<'_>,
        inner: std::ops::Range<usize>,
        layer: &PreparedLayer,
        depth: usize,
        scratch: &mut Vec<Vec<u8>>,
    ) -> Result<(), CpuRenderError> {
        let Some([lx0, ly0, lx1, ly1]) = layer.span else {
            return Ok(());
        };
        let Some([x0, y0, x1, y1]) = intersect_spans([lx0, ly0, lx1, ly1], self.band_span()) else {
            return Ok(());
        };
        let layer_w = (x1 - x0) as usize;
        let layer_h = (y1 - y0) as usize;
        let band_rows = layer_h.min(CPU_LAYER_BAND_ROWS);
        let band_bytes = layer_w * band_rows * 4;
        if scratch.len() <= depth {
            scratch.resize_with(depth + 1, Vec::new);
        }
        let mut band_pixels = std::mem::take(&mut scratch[depth]);
        if band_pixels.capacity() < band_bytes {
            let additional = band_bytes - band_pixels.len();
            band_pixels
                .try_reserve(additional)
                .map_err(|_| CpuRenderError::AllocationFailed {
                    bytes: band_bytes as u64,
                })?;
        }
        band_pixels.resize(band_bytes, 0u8);
        let solid_box = layer.clip.as_ref().and_then(PreparedShape::solid_box);
        let mut band = Frame {
            pixels: band_pixels,
            origin: [x0 as usize, y0 as usize],
            width: layer_w,
            height: band_rows,
            frame_width: self.frame_width,
            frame_height: self.frame_height,
            scale_x: self.scale_x,
            scale_y: self.scale_y,
            logical: self.logical,
        };
        let mut cur_y = y0 as usize;
        let end_y = y1 as usize;
        let mut result = Ok(());
        while cur_y < end_y {
            let rows_here = (end_y - cur_y).min(band_rows);
            band.origin = [x0 as usize, cur_y];
            band.height = rows_here;
            let active_len = layer_w * rows_here * 4;
            band.pixels[..active_len].fill(0);
            if let Err(err) = band.execute_range(ctx, inner.clone(), depth + 1, scratch, None) {
                result = Err(err);
                break;
            }
            self.composite_band(&band, layer.clip.as_ref(), solid_box, layer.opacity);
            cur_y += rows_here;
        }
        scratch[depth] = band.pixels;
        result
    }

    fn composite_band(
        &mut self,
        band: &Frame,
        clip: Option<&PreparedShape>,
        solid_box: Option<[u32; 4]>,
        opacity: Opacity,
    ) {
        let opaque = opacity.is_opaque();
        let alpha_scale = opacity.get();
        let bx0 = band.origin[0];
        let by0 = band.origin[1];
        for local_y in 0..band.height {
            let y = by0 + local_y;
            let row_in_solid =
                solid_box.is_some_and(|[_, sy0, _, sy1]| (y as u32) >= sy0 && (y as u32) < sy1);
            let src_row_start = local_y * band.width * 4;
            let dst_row_start = ((y - self.origin[1]) * self.width + (bx0 - self.origin[0])) * 4;
            let src_row = &band.pixels[src_row_start..src_row_start + band.width * 4];
            let dst_row = &mut self.pixels[dst_row_start..dst_row_start + band.width * 4];
            for (local_x, (src_px, dst_px)) in src_row
                .as_chunks::<4>()
                .0
                .iter()
                .zip(dst_row.as_chunks_mut::<4>().0.iter_mut())
                .enumerate()
            {
                if *src_px == [0, 0, 0, 0] {
                    continue;
                }
                let x = bx0 + local_x;
                let clip_cov = match clip {
                    None => 1.0,
                    Some(_)
                        if row_in_solid
                            && solid_box.is_some_and(|[sx0, _, sx1, _]| {
                                (x as u32) >= sx0 && (x as u32) < sx1
                            }) =>
                    {
                        1.0
                    }
                    Some(shape) => shape.coverage(x as u32, y as u32).outer(),
                };
                if clip_cov <= 0.0 {
                    continue;
                }
                if opaque && clip_cov >= 1.0 && src_px[3] == 255 {
                    *dst_px = *src_px;
                    continue;
                }
                let factor = alpha_scale * clip_cov;
                let source = [
                    srgb::decode(src_px[0]) * factor,
                    srgb::decode(src_px[1]) * factor,
                    srgb::decode(src_px[2]) * factor,
                    (f32::from(src_px[3]) / 255.0) * factor,
                ];
                *dst_px = blended(*dst_px, source);
            }
        }
    }
    /// Draws a shape from its prepared coverage: with the silhouette's
    /// coverage `c_o`, the border's share `c_b` and premultiplied paints `F`
    /// and `B`, the source is `B·c_b + F·(c_o − B.a·c_b)`, blended once.
    fn draw_shape(&mut self, shape: &PreparedShape, fill: [f32; 4], border: [f32; 4]) {
        let band = self.band_span();
        if intersect_spans(shape.span(), band).is_none() {
            return;
        }
        let source = |coverage: ShapeCoverage| -> [f32; 4] {
            let (outer, band) = (coverage.outer(), coverage.border());
            let inside = outer - border[3] * band;
            std::array::from_fn(|channel| border[channel] * band + fill[channel] * inside)
        };
        let mut memo = None;
        runs::for_each_in_rows(shape, band[1]..band[3], |row, columns, coverage| {
            self.fill_run(
                row as usize,
                columns.start as usize..columns.end as usize,
                source(coverage),
                &mut memo,
            );
        });
    }

    /// Draws a stroke from its prepared coverage: the premultiplied color
    /// times the coverage, blended once per pixel of the tiles that can
    /// hold any.
    fn draw_stroke(&mut self, stroke: &PreparedStroke, color: [f32; 4]) {
        let span = stroke.span();
        let band = self.band_span();
        if intersect_spans(span, band).is_none() {
            return;
        }
        let mut memo = None;
        if span[0] >= band[0] && span[1] >= band[1] && span[2] <= band[2] && span[3] <= band[3] {
            stroke.for_each_covered(|column, row, coverage| {
                let column = column as usize;
                self.fill_run(
                    row as usize,
                    column..column + 1,
                    color.map(|channel| channel * coverage),
                    &mut memo,
                );
            });
        } else {
            for [tx0, ty0, tx1, ty1] in stroke.tiles() {
                let cx0 = tx0.max(band[0]);
                let cy0 = ty0.max(band[1]);
                let cx1 = tx1.min(band[2]);
                let cy1 = ty1.min(band[3]);
                if cx1 <= cx0 || cy1 <= cy0 {
                    continue;
                }
                for row in cy0..cy1 {
                    for column in cx0..cx1 {
                        let coverage = stroke.coverage(column, row).coverage();
                        if coverage > 0.0 {
                            let col = column as usize;
                            self.fill_run(
                                row as usize,
                                col..col + 1,
                                color.map(|channel| channel * coverage),
                                &mut memo,
                            );
                        }
                    }
                }
            }
        }
    }

    /// Source-over of one linear premultiplied `source` onto the pixels
    /// `columns` of `row`. A source that adds nothing leaves them unread, an
    /// opaque one replaces them unread, and any other is blended, reusing
    /// `memo`'s result while the source and the stored bytes repeat, as they
    /// do across a uniform background.
    fn fill_run(
        &mut self,
        row: usize,
        columns: std::ops::Range<usize>,
        source: [f32; 4],
        memo: &mut Option<Blend>,
    ) {
        if source.iter().all(|channel| *channel <= 0.0) {
            return;
        }
        if row < self.origin[1] || row >= self.origin[1] + self.height {
            return;
        }
        let col_start = columns.start.max(self.origin[0]);
        let col_end = columns.end.min(self.origin[0] + self.width);
        if col_end <= col_start {
            return;
        }
        let start = ((row - self.origin[1]) * self.width + (col_start - self.origin[0])) * 4;
        let pixels = &mut self.pixels[start..start + (col_end - col_start) * 4];
        if source[3] >= 1.0 {
            // Nothing of the destination remains: `blended` would return
            // these bytes for any stored pixel.
            let bytes = encoded(source);
            for pixel in pixels.as_chunks_mut::<4>().0 {
                *pixel = bytes;
            }
            return;
        }
        for pixel in pixels.as_chunks_mut::<4>().0 {
            let stored = *pixel;
            let result = match *memo {
                Some(Blend {
                    stored: before,
                    source: with,
                    result,
                }) if before == stored && with == source => result,
                _ => {
                    let result = blended(stored, source);
                    *memo = Some(Blend {
                        stored,
                        source,
                        result,
                    });
                    result
                }
            };
            *pixel = result;
        }
    }

    fn draw(
        &mut self,
        scene: &DisplayList,
        command: &DrawCommand,
        mapping: &FrameMapping,
    ) -> Result<(), CpuRenderError> {
        let (rect, color, clip, source, turn) = match *command {
            DrawCommand::FillRect { rect, color } => {
                (rect, color, None, Source::Fill, QuarterTurn::None)
            }
            DrawCommand::DrawMask {
                rect,
                mask,
                paint,
                turn,
                blend,
                clip,
            } => {
                let mask = scene.mask(mask).ok_or(CpuRenderError::InvalidReference)?;
                let color = match paint {
                    Paint::Solid(color) => color,
                    Paint::Gradient(id) => match scene
                        .gradient(id)
                        .ok_or(CpuRenderError::InvalidReference)?
                        .prepare_paint(mapping)
                        .map_err(SceneError::from)?
                    {
                        pert_ui_scene::PreparedPaint::Solid(color) => color,
                        pert_ui_scene::PreparedPaint::Gradient(params) => {
                            self.draw_gradient_mask(
                                scene, mask, rect, clip, turn, blend, id, params,
                            );
                            return Ok(());
                        }
                    },
                    _ => return Err(CpuRenderError::Unsupported),
                };
                let contrast_k = blend.contrast_factor(color);
                (rect, color, clip, Source::Mask(mask, contrast_k), turn)
            }
            DrawCommand::DrawImage {
                rect,
                image,
                tint,
                sampling,
                turn,
                clip,
            } => {
                let image = scene.image(image).ok_or(CpuRenderError::InvalidReference)?;
                (rect, tint, clip, Source::Image(image, sampling), turn)
            }
            // Strokes are drawn by `draw_stroke`; anything else was refused.
            _ => return Err(CpuRenderError::Unsupported),
        };
        let [x, y, w, h] = rect.values().map(f64::from);
        let (width, height) = self.logical;
        let [cx, cy, cw, ch] = clip.map_or([0.0, 0.0, width, height], |clip| {
            clip.values().map(f64::from)
        });
        let left = x.max(0.0).max(cx);
        let right = (x + w).min(width).min(cx + cw);
        let top = y.max(0.0).max(cy);
        let bottom = (y + h).min(height).min(cy + ch);
        if right <= left || bottom <= top || color.alpha() == 0.0 {
            return Ok(());
        }
        // Pixel `i` is covered when its center `i + 0.5` lies in the half-open
        // physical span: a center on the leading edge is in, one on the
        // trailing edge out.
        let span = |start: f64, end: f64, scale: f64, limit: usize| {
            let first = (start * scale - 0.5).ceil().clamp(0.0, limit as f64) as usize;
            let past = (end * scale - 0.5).ceil().clamp(0.0, limit as f64) as usize;
            first..past
        };
        let columns = span(left, right, self.scale_x, self.frame_width);
        let rows = span(top, bottom, self.scale_y, self.frame_height);
        let columns =
            columns.start.max(self.origin[0])..columns.end.min(self.origin[0] + self.width);
        let rows = rows.start.max(self.origin[1])..rows.end.min(self.origin[1] + self.height);
        if columns.is_empty() || rows.is_empty() {
            return Ok(());
        }
        let tint = premultiplied(color);
        if matches!(source, Source::Fill) {
            let mut memo = None;
            for row in rows {
                self.fill_run(row, columns.clone(), tint, &mut memo);
            }
            return Ok(());
        }
        for row in rows {
            let center_y = (row as f64 + 0.5) / self.scale_y;
            let v = ((center_y - y) / h) as f32;
            for column in columns.clone() {
                let source_color = match &source {
                    Source::Fill => tint,
                    Source::Mask(mask, contrast_k) => {
                        let center_x = (column as f64 + 0.5) / self.scale_x;
                        let u = ((center_x - x) / w) as f32;
                        let [su, sv] = turn.source(u, v);
                        let raw = sample_mask(mask, su, sv);
                        let coverage = pert_ui_scene::MaskBlend::apply_contrast(raw, *contrast_k);
                        tint.map(|channel| channel * coverage)
                    }
                    Source::Image(image, sampling) => {
                        let center_x = (column as f64 + 0.5) / self.scale_x;
                        let u = ((center_x - x) / w) as f32;
                        let [su, sv] = turn.source(u, v);
                        let texel = sample_image(image, *sampling, su, sv);
                        [
                            texel[0] * tint[0],
                            texel[1] * tint[1],
                            texel[2] * tint[2],
                            texel[3] * tint[3],
                        ]
                    }
                };
                self.blend_at(column, row, source_color);
            }
        }
        Ok(())
    }

    /// Draws one prepared analytic box shadow, using the uniform-run blender
    /// across its `solid_box` interior and the 1D-separable row evaluator on
    /// its perimeter strips.
    fn draw_shadow(&mut self, shadow: &PreparedShadow, color: [f32; 4]) {
        let span = shadow.span();
        let band = self.band_span();
        let Some([cx0, cy0, cx1, cy1]) = intersect_spans(span, band) else {
            return;
        };
        let mut memo = None;
        let solid = shadow.solid_box();
        if let Some([x0, y0, x1, y1]) = solid {
            let ry0 = y0.max(band[1]);
            let ry1 = y1.min(band[3]);
            for row in ry0..ry1 {
                self.fill_run(row as usize, x0 as usize..x1 as usize, color, &mut memo);
            }
        }
        if span[1] >= band[1] && span[3] <= band[3] {
            shadow.for_each_row(|y, x_start, coverages| {
                let row = y as usize;
                let x0 = x_start as usize;
                let x1 = x0 + coverages.len();
                let c_start = x0.max(self.origin[0]);
                let c_end = x1.min(self.origin[0] + self.width);
                if c_end <= c_start {
                    return;
                }
                let coverages = &coverages[c_start - x0..c_end - x0];
                let start = ((row - self.origin[1]) * self.width + (c_start - self.origin[0])) * 4;
                let pixels = &mut self.pixels[start..start + coverages.len() * 4];
                for (pixel, &cov) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(coverages) {
                    if cov <= 0.0 {
                        continue;
                    }
                    let source = color.map(|channel| channel * cov);
                    if source[3] <= 0.0 && source[..3].iter().all(|channel| *channel <= 0.0) {
                        continue;
                    }
                    let stored = *pixel;
                    let result = match memo {
                        Some(Blend {
                            stored: before,
                            source: with,
                            result,
                        }) if before == stored && with == source => result,
                        _ => {
                            let result = blended(stored, source);
                            memo = Some(Blend {
                                stored,
                                source,
                                result,
                            });
                            result
                        }
                    };
                    *pixel = result;
                }
            });
        } else {
            for y in cy0..cy1 {
                let row = y as usize;
                let in_solid_row = solid.is_some_and(|[_, sy0, _, sy1]| y >= sy0 && y < sy1);
                for x in cx0..cx1 {
                    if in_solid_row && solid.is_some_and(|[sx0, _, sx1, _]| x >= sx0 && x < sx1) {
                        continue;
                    }
                    let cov = shadow.coverage(x, y);
                    if cov <= 0.0 {
                        continue;
                    }
                    let source = color.map(|channel| channel * cov);
                    self.blend_at(x as usize, row, source);
                }
            }
        }
    }

    /// Source-over of linear premultiplied `source` onto frame pixel `(x, y)`
    /// if inside this frame/band.
    fn blend_at(&mut self, x: usize, y: usize, source: [f32; 4]) {
        if x < self.origin[0]
            || x >= self.origin[0] + self.width
            || y < self.origin[1]
            || y >= self.origin[1] + self.height
        {
            return;
        }
        self.blend(
            (y - self.origin[1]) * self.width + (x - self.origin[0]),
            source,
        );
    }

    /// Source-over of linear premultiplied `source` onto one stored pixel.
    fn blend(&mut self, pixel: usize, source: [f32; 4]) {
        if source[3] <= 0.0 && source[..3].iter().all(|channel| *channel <= 0.0) {
            return;
        }
        let stored = &mut self.pixels[pixel * 4..pixel * 4 + 4];
        let result = blended([stored[0], stored[1], stored[2], stored[3]], source);
        stored.copy_from_slice(&result);
    }
}

/// Source-over of linear premultiplied `source` onto stored sRGB-encoded
/// premultiplied bytes, stored again.
fn blended(stored: [u8; 4], source: [f32; 4]) -> [u8; 4] {
    let keep = 1.0 - source[3];
    let destination = [
        srgb::decode(stored[0]),
        srgb::decode(stored[1]),
        srgb::decode(stored[2]),
        f32::from(stored[3]) / 255.0,
    ];
    encoded([
        source[0] + destination[0] * keep,
        source[1] + destination[1] * keep,
        source[2] + destination[2] * keep,
        source[3] + destination[3] * keep,
    ])
}

/// The texel coordinates and weights of bilinear filtering at `(u, v)` with
/// clamp-to-edge addressing: two columns, two rows and their fractions.
fn bilinear(width: u32, height: u32, u: f32, v: f32) -> ([usize; 2], [usize; 2], f32, f32) {
    let axis = |position: f32, size: u32| {
        let texel = position * size as f32 - 0.5;
        let floor = texel.floor();
        let fraction = texel - floor;
        let last = size as f32 - 1.0;
        let first = floor.clamp(0.0, last) as usize;
        let second = (floor + 1.0).clamp(0.0, last) as usize;
        ([first, second], fraction)
    };
    let (columns, fx) = axis(u, width);
    let (rows, fy) = axis(v, height);
    (columns, rows, fx, fy)
}

/// Linear coverage of `mask` at `(u, v)`, filtered bilinearly.
fn sample_mask(mask: &MaskImage, u: f32, v: f32) -> f32 {
    let (width, height) = (mask.width(), mask.height());
    let pixels = mask.pixels();
    let (columns, rows, fx, fy) = bilinear(width, height, u, v);
    let at = |column: usize, row: usize| f32::from(pixels[row * width as usize + column]) / 255.0;
    let top = at(columns[0], rows[0]) * (1.0 - fx) + at(columns[1], rows[0]) * fx;
    let bottom = at(columns[0], rows[1]) * (1.0 - fx) + at(columns[1], rows[1]) * fx;
    top * (1.0 - fy) + bottom * fy
}

/// Linear premultiplied color of `image` at `(u, v)`.
fn sample_image(image: &RasterImage, sampling: ImageSampling, u: f32, v: f32) -> [f32; 4] {
    let (width, height) = (image.width(), image.height());
    let pixels = image.pixels();
    let texel = |column: usize, row: usize| {
        let start = (row * width as usize + column) * 4;
        let bytes = &pixels[start..start + 4];
        [
            srgb::decode(bytes[0]),
            srgb::decode(bytes[1]),
            srgb::decode(bytes[2]),
            f32::from(bytes[3]) / 255.0,
        ]
    };
    if sampling == ImageSampling::Nearest {
        let index = |position: f32, size: u32| {
            (position * size as f32)
                .floor()
                .clamp(0.0, size as f32 - 1.0) as usize
        };
        return texel(index(u, width), index(v, height));
    }
    let (columns, rows, fx, fy) = bilinear(width, height, u, v);
    let [a, b, c, d] = [
        texel(columns[0], rows[0]),
        texel(columns[1], rows[0]),
        texel(columns[0], rows[1]),
        texel(columns[1], rows[1]),
    ];
    std::array::from_fn(|channel| {
        let top = a[channel] * (1.0 - fx) + b[channel] * fx;
        let bottom = c[channel] * (1.0 - fx) + d[channel] * fx;
        top * (1.0 - fy) + bottom * fy
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_filled_run_is_the_per_pixel_blend() -> Result<(), Box<dyn std::error::Error>> {
        // Stored pixels that repeat and vary: opaque, translucent and clear.
        let stored: Vec<[u8; 4]> = (0..64u8)
            .map(|index| match index % 4 {
                0 | 1 => [40, 90, 200, 255],
                2 => [index, 255 - index, index * 3, 255],
                _ => [index / 2, index / 3, index / 4, index],
            })
            .collect();
        let width = stored.len();
        let sources = [
            // Nothing, opaque, translucent, and coverage-scaled paints.
            [0.0, 0.0, 0.0, 0.0],
            [0.2, 0.4, 0.6, 1.0],
            [0.1, 0.2, 0.3, 0.5],
            [0.25, 0.0, 0.0, 0.25],
            [0.999, 0.999, 0.999, 0.999],
        ];
        for source in sources {
            let mut frame = Frame {
                pixels: stored.iter().flatten().copied().collect(),
                origin: [0, 0],
                width,
                height: 1,
                frame_width: width,
                frame_height: 1,
                scale_x: 1.0,
                scale_y: 1.0,
                logical: (width as f64, 1.0),
            };
            // The run leaves the first and last pixel alone.
            frame.fill_run(0, 1..width - 1, source, &mut None);
            let expected: Vec<u8> = stored
                .iter()
                .enumerate()
                .flat_map(|(index, pixel)| {
                    if index == 0 || index == width - 1 {
                        *pixel
                    } else {
                        blended(*pixel, source)
                    }
                })
                .collect();
            assert_eq!(frame.pixels, expected, "{source:?}");
        }
        Ok(())
    }

    #[test]
    fn cpu_shadow_renders_and_refuses_out_of_range_cleanly()
    -> Result<(), Box<dyn std::error::Error>> {
        use pert_ui_runtime::{
            Component, DrawError, Element, Length, Painter, Point, Rect, Runtime, RuntimeError,
            Shadow, Shape, UpdateContext, Viewport,
        };
        struct ShadowCard {
            blur: f32,
            as_shape: bool,
        }
        impl Component for ShadowCard {
            fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
                Ok(())
            }
            fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
                p.fill_rect(Rect::new(0.0, 0.0, 100.0, 100.0)?, Color::WHITE);
                let r = Rect::new(25.0, 25.0, 50.0, 50.0)?;
                let sh = Shape::rounded(Length::new(8.0)?);
                let color = Color::from_linear(0.0, 0.0, 0.0, 0.5)?;
                if self.as_shape {
                    p.fill_shape(r, sh, color)?;
                } else {
                    p.shadow_shape(r, sh, Shadow::new(Length::new(self.blur)?), color);
                }
                Ok(())
            }
        }
        let render = |blur: f32, as_shape: bool, cpu: &mut CpuRenderer| {
            let mut ui = Runtime::with_fonts(pert_ui_runtime::FontSource::none());
            ui.set_viewport(Viewport::new(100.0, 100.0, 1.0).unwrap())
                .unwrap();
            ui.mount_tree(Element::new("c", ShadowCard { blur, as_shape }))
                .unwrap();
            ui.flush(std::time::Duration::ZERO).unwrap();
            cpu.render(&ui.paint().unwrap())
        };
        let mut cpu = CpuRenderer::new();
        // Zero-blur shadow matches fill_shape byte-for-byte.
        let zero_shadow = render(0.0, false, &mut cpu)?;
        let filled = render(0.0, true, &mut cpu)?;
        assert_eq!(zero_shadow.pixels(), filled.pixels());

        // Blurred shadow darkens outside the casting box and stays symmetric.
        let blurred = render(12.0, false, &mut cpu)?;
        let px = |x: u32, y: u32| blurred.pixels()[((y * 100 + x) * 4) as usize];
        // Just outside top edge vs just outside bottom edge: symmetric!
        assert_eq!(px(50, 20), px(50, 79));
        assert!(px(50, 20) < 255, "shadow must darken outside box");
        assert!(
            px(50, 50) < px(50, 20),
            "interior darker than outer falloff"
        );
        assert_eq!(px(0, 0), 255, "far corner stays white");

        // OutOfRange shadow refuses the frame and leaves the renderer usable.
        let err = render(200_000.0, false, &mut cpu).unwrap_err();
        assert!(matches!(
            err,
            CpuRenderError::Shape(ShapePrepareError::OutOfRange)
        ));
        let after = render(8.0, false, &mut cpu)?;
        assert_eq!(after.width(), 100);
        // Offset shadow shifts peak downward.
        let mut ui = Runtime::with_fonts(pert_ui_runtime::FontSource::none());
        ui.set_viewport(Viewport::new(100.0, 100.0, 1.0)?)?;
        struct Offset;
        impl Component for Offset {
            fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
                Ok(())
            }
            fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
                p.fill_rect(Rect::new(0.0, 0.0, 100.0, 100.0)?, Color::WHITE);
                p.shadow_shape(
                    Rect::new(30.0, 30.0, 40.0, 40.0)?,
                    Shape::rounded(Length::new(6.0)?),
                    Shadow::new(Length::new(10.0)?).with_offset(Point::new(0.0, 6.0)?),
                    Color::from_linear(0.0, 0.0, 0.0, 0.5)?,
                );
                Ok(())
            }
        }
        ui.mount_tree(Element::new("o", Offset))?;
        ui.flush(std::time::Duration::ZERO)?;
        let off = cpu.render(&ui.paint()?)?;
        assert!(
            off.pixels()[((74 * 100 + 50) * 4) as usize]
                < off.pixels()[((25 * 100 + 50) * 4) as usize]
        );
        Ok(())
    }

    #[test]
    #[ignore = "timing probe: run in release mode with --ignored --nocapture"]
    fn cpu_shadow_timing_probe() -> Result<(), Box<dyn std::error::Error>> {
        use pert_ui_runtime::{
            ColorRole, Component, DrawError, Element, Length, Painter, Point, Rect, Runtime,
            RuntimeError, Shadow, Shape, ThemeMode, UpdateContext, Viewport,
        };
        use std::time::{Duration, Instant};

        struct Panel {
            rect: Rect,
            blur: f32,
            offset_y: f32,
            with_shadow: bool,
        }
        impl Component for Panel {
            fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
                Ok(())
            }
            fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
                p.fill_rect(Rect::from_size(p.size()), p.color(ColorRole::Background));
                let shape = Shape::rounded(Length::new(8.0)?);
                if self.with_shadow {
                    let shadow = Shadow::new(Length::new(self.blur)?)
                        .with_offset(Point::new(0.0, self.offset_y)?);
                    p.shadow_shape(self.rect, shape, shadow, p.color(ColorRole::Shadow));
                }
                p.fill_shape(self.rect, shape, p.color(ColorRole::Surface))
            }
        }

        let mut cpu = CpuRenderer::new();
        for (label, rect, blur, offset_y) in [
            (
                "2x dialog (440x260, blur 24, 1280x800@2x)",
                Rect::new(420.0, 270.0, 440.0, 260.0)?,
                24.0,
                8.0,
            ),
            (
                "2x popover (240x180, blur 12, 1280x800@2x)",
                Rect::new(520.0, 310.0, 240.0, 180.0)?,
                12.0,
                4.0,
            ),
        ] {
            let build = |with_shadow: bool| -> Result<DisplayList, Box<dyn std::error::Error>> {
                let mut ui = Runtime::with_fonts(pert_ui_runtime::FontSource::none());
                ui.set_viewport(Viewport::new(1280.0, 800.0, 2.0)?)?;
                ui.theme().set_mode(ThemeMode::Light)?;
                ui.mount_tree(Element::new(
                    "p",
                    Panel {
                        rect,
                        blur,
                        offset_y,
                        with_shadow,
                    },
                ))?;
                ui.flush(Duration::ZERO)?;
                Ok(ui.paint()?)
            };
            let base_scene = build(false)?;
            let shadow_scene = build(true)?;
            let _ = cpu.render(&base_scene)?;
            let _ = cpu.render(&shadow_scene)?;
            let mut base_us = Vec::new();
            let mut shadow_us = Vec::new();
            for _ in 0..15 {
                let t0 = Instant::now();
                let _ = std::hint::black_box(cpu.render(&base_scene)?);
                base_us.push(t0.elapsed().as_micros());
                let t1 = Instant::now();
                let _ = std::hint::black_box(cpu.render(&shadow_scene)?);
                shadow_us.push(t1.elapsed().as_micros());
            }
            base_us.sort_unstable();
            shadow_us.sort_unstable();
            let b_med = base_us[base_us.len() / 2];
            let s_med = shadow_us[shadow_us.len() / 2];
            println!(
                "{label}: base median {b_med} us, with shadow median {s_med} us, shadow delta {} us",
                s_med.saturating_sub(b_med)
            );
            if let Some(path) = std::env::var_os("PERT_UI_SHADOW_LIGHT_PNG")
                && blur == 24.0
            {
                let frame = cpu.render(&shadow_scene)?;
                std::fs::write(path, frame.encode_png())?;
            }
        }
        Ok(())
    }
}
