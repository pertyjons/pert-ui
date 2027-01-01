//! Rendering a display list into a frame, with the coverage kept between frames.

use crate::{
    blend::{encoded, premultiplied},
    frame::{CPU_LAYER_BAND_ROWS, Frame, RenderCtx},
    gradients::{self, ShapePaint},
    prepare::{Checked, PreparedOp, ShadowOp, Shape, check},
};
use pert_ui_scene::{
    CaptureHost, CaptureRenderError, DisplayList, DrawCommand, ExternalTextureId, FrameError,
    FrameImage, FrameMapping, LimitError, PreparedLayer, PreparedStroke, RasterImage, SceneError,
    ShadowCaster, ShapePrepareError, VectorRasterizer,
};
use std::collections::{HashMap, hash_map::Entry};

/// Maximum stacked scratch bytes held by CPU isolated layer buffers (64 MiB),
/// separate from [`FrameImage::MAX_BYTES`].
const CPU_LAYER_BUDGET: u64 = 64 * 1024 * 1024;

/// Borrowed pixel snapshot of a host-owned external texture for one CPU render
/// pass.
///
/// Pixels are row-major RGBA8 without padding in sRGB encoding, matching the
/// representation of GPU `Rgba8UnormSrgb` readbacks and [`RasterImage::pixels`]:
///
/// - For [`ExternalTextureAlpha::Premultiplied`](pert_ui_scene::ExternalTextureAlpha::Premultiplied),
///   RGB channels hold sRGB-encoded linear-premultiplied color and the alpha
///   byte is linear coverage.
/// - For [`ExternalTextureAlpha::Opaque`](pert_ui_scene::ExternalTextureAlpha::Opaque),
///   RGB channels hold sRGB-encoded linear color and the alpha byte is ignored
///   (treated as `1.0`).
///
/// Construct with [`Self::from_premultiplied_srgba8`] for GPU readbacks or
/// already-premultiplied buffers without copying or double-premultiplying, or
/// borrow an existing [`RasterImage`] with [`Self::from_raster_image`].
#[derive(Clone, Copy, Debug)]
#[must_use]
pub struct ExternalTextureSnapshot<'a> {
    width: u32,
    height: u32,
    pixels: &'a [u8],
}

impl<'a> ExternalTextureSnapshot<'a> {
    /// Borrows validated, already-premultiplied (or opaque) sRGB-encoded RGBA8
    /// pixels without copying or re-premultiplying them.
    ///
    /// # Errors
    /// Returns [`SceneError::InvalidImage`] for a zero dimension, a byte count
    /// other than `width * height * 4`, or more than [`RasterImage::MAX_BYTES`].
    pub fn from_premultiplied_srgba8(
        width: u32,
        height: u32,
        pixels: &'a [u8],
    ) -> Result<Self, SceneError> {
        let count = u64::from(width) * u64::from(height);
        if count == 0
            || count > RasterImage::MAX_BYTES as u64 / 4
            || count * 4 != pixels.len() as u64
        {
            return Err(SceneError::InvalidImage {
                width,
                height,
                bytes: pixels.len(),
            });
        }
        Ok(Self {
            width,
            height,
            pixels,
        })
    }

    /// Borrows an already-validated, premultiplied [`RasterImage`] without
    /// copying or re-premultiplying its pixels.
    pub fn from_raster_image(image: &'a RasterImage) -> Self {
        Self {
            width: image.width(),
            height: image.height(),
            pixels: image.pixels(),
        }
    }

    /// Width in pixels.
    #[must_use]
    pub const fn width(self) -> u32 {
        self.width
    }

    /// Height in pixels.
    #[must_use]
    pub const fn height(self) -> u32 {
        self.height
    }

    /// Borrowed row-major sRGB-encoded RGBA8 bytes without padding.
    #[must_use]
    pub const fn pixels(self) -> &'a [u8] {
        self.pixels
    }
}

/// Resolves host-owned [`ExternalTextureId`] handles into borrowed
/// [`ExternalTextureSnapshot`] pixels during one [`CpuRenderer`] render pass.
///
/// Hosts pass a temporary resolver to
/// [`CpuRenderer::render_with_external_textures`] (or
/// [`CpuRenderer::serve_captures_with_external_textures`]) rather than storing
/// callbacks on [`CpuRenderer`], keeping `CpuRenderer: Send + Sync`.
///
/// # Contract
///
/// - Each unique [`ExternalTextureId`] referenced anywhere in the scene
///   (including inside skipped or zero-opacity layers) is resolved **at most
///   once** per render, before output pixels are allocated or band-striped
///   layers run.
/// - Return `None` when a texture is unregistered or unavailable;
///   [`CpuRenderer`] then refuses the frame with
///   [`CpuRenderError::Drawing`] holding
///   [`SceneError::UnresolvedExternalTexture`] rather than drawing synthetic
///   placeholder pixels.
/// - Captures containing external textures require synchronous capture service
///   with frozen UI state and a correlated external-resource snapshot; an
///   asynchronous render-thread readback must correlate its snapshot with the
///   captured UI frame explicitly.
/// - Snapshots hold sRGB-encoded premultiplied RGBA8 pixels. Hosts reading back
///   linear or floating-point GPU textures (`Rgba8Unorm`, `Rgba16Float`) must
///   encode them to sRGB8 (and clamp HDR values above `1.0`, which cannot be
///   represented losslessly in 8-bit sRGB snapshots).
///
/// ```
/// use pert_ui_cpu::{CpuRenderer, ExternalTextureResolver, ExternalTextureSnapshot};
/// use pert_ui_scene::{
///     Color, DisplayList, DrawCommand, ExternalTextureAlpha, ExternalTextureId, ImageSampling,
///     QuarterTurn, Rect, Viewport,
/// };
///
/// struct SingleTexture {
///     id: ExternalTextureId,
///     pixels: [u8; 4],
/// }
/// impl ExternalTextureResolver for SingleTexture {
///     fn resolve(&self, id: ExternalTextureId) -> Option<ExternalTextureSnapshot<'_>> {
///         (id == self.id)
///             .then(|| ExternalTextureSnapshot::from_premultiplied_srgba8(1, 1, &self.pixels).ok())
///             .flatten()
///     }
/// }
///
/// let id = ExternalTextureId::from_raw(1).expect("non-zero");
/// let mut scene = DisplayList::new(Viewport::new(2.0, 2.0, 1.0)?, Color::BACKGROUND);
/// scene.push(DrawCommand::draw_external_texture(
///     Rect::new(0.0, 0.0, 2.0, 2.0)?,
///     id,
///     ImageSampling::Nearest,
///     QuarterTurn::None,
///     ExternalTextureAlpha::Opaque,
///     Color::WHITE,
///     None,
/// ));
/// let resolver = SingleTexture { id, pixels: [255, 0, 0, 0] };
/// let mut cpu = CpuRenderer::new();
/// let frame = cpu.render_with_external_textures(&scene, &resolver)?;
/// assert_eq!(&frame.pixels()[..4], &[255, 0, 0, 255]);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub trait ExternalTextureResolver {
    /// Returns the borrowed pixel snapshot for `id`, or `None` if `id` is not
    /// registered or unavailable.
    fn resolve(&self, id: ExternalTextureId) -> Option<ExternalTextureSnapshot<'_>>;
}

/// Empty resolver used when no external textures are supplied.
struct NoExternalTextures;

impl ExternalTextureResolver for NoExternalTextures {
    fn resolve(&self, _id: ExternalTextureId) -> Option<ExternalTextureSnapshot<'_>> {
        None
    }
}

/// Why a scene could not be rendered.
///
/// Every refusal happens before any pixel is written, so the renderer stays
/// usable for the next scene.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum CpuRenderError {
    /// Scene-level drawing failure: preparing the scene's vectors failed (with
    /// the errors of [`VectorRasterizer::prepare_fills`] for a fill and of
    /// [`PreparedStroke::new`] for a stroke), or a `DrawExternalTexture`
    /// command referenced an [`ExternalTextureId`] that the resolver did not
    /// supply ([`SceneError::UnresolvedExternalTexture`]).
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

impl From<pert_ui_scene::LayerPrepareError> for CpuRenderError {
    /// Keeps the typed cause.
    fn from(error: pert_ui_scene::LayerPrepareError) -> Self {
        match error {
            pert_ui_scene::LayerPrepareError::Scene(error) => Self::Drawing(error),
            pert_ui_scene::LayerPrepareError::Limit(limit) => Self::Limit(limit),
            pert_ui_scene::LayerPrepareError::Shape(error) => Self::Shape(error),
            _ => Self::Unsupported,
        }
    }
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

/// Refuses layers whose scratch bands, held at once by a layer and those it is
/// inside, take more than [`CPU_LAYER_BUDGET`].
fn check_layer_budget(layers: &[PreparedLayer]) -> Result<(), CpuRenderError> {
    let mut held: Vec<u64> = Vec::with_capacity(layers.len());
    for layer in layers {
        let own = layer.span().map_or(0, |[x0, y0, x1, y1]| {
            let rows = u64::from(y1 - y0).min(CPU_LAYER_BAND_ROWS as u64);
            u64::from(x1 - x0).saturating_mul(rows).saturating_mul(4)
        });
        let bytes = own.saturating_add(layer.parent().map_or(0, |parent| held[parent]));
        if bytes > CPU_LAYER_BUDGET {
            return Err(CpuRenderError::Limit(LimitError::LayerBudget {
                bytes,
                max: CPU_LAYER_BUDGET,
            }));
        }
        held.push(bytes);
    }
    Ok(())
}

/// What the commands of a scene need, prepared in command order.
struct Validated<'a> {
    shapes: Vec<Shape>,
    shadows: Vec<ShadowOp>,
    external_textures: HashMap<ExternalTextureId, ExternalTextureSnapshot<'a>>,
}

/// Checks every command of `scene`, preparing its shapes and shadows, and
/// resolves each external texture once.
fn validate<'a>(
    scene: &DisplayList,
    mapping: &FrameMapping,
    resolver: &'a dyn ExternalTextureResolver,
) -> Result<Validated<'a>, CpuRenderError> {
    let mut validated = Validated {
        shapes: Vec::new(),
        shadows: Vec::new(),
        external_textures: HashMap::new(),
    };
    for command in scene.commands() {
        match check(scene, command, mapping)? {
            Checked::Other => {}
            Checked::Shape(shape) => validated.shapes.push(shape),
            Checked::Shadow(shadow) => validated.shadows.push(shadow),
        }
        if let DrawCommand::DrawExternalTexture { texture, .. } = *command
            && let Entry::Vacant(slot) = validated.external_textures.entry(texture)
        {
            let snapshot = resolver
                .resolve(texture)
                .ok_or(SceneError::UnresolvedExternalTexture(texture))?;
            slot.insert(snapshot);
        }
    }
    Ok(validated)
}

/// One operation per command of `scene`, whose fills are masks, so that the
/// bands of a layer can each run its slice of them; and the index of the
/// gradient fill most worth keeping between frames, if any is.
fn operations(
    scene: &DisplayList,
    mapping: &FrameMapping,
    shapes: Vec<Shape>,
    shadows: Vec<ShadowOp>,
    layers: Vec<PreparedLayer>,
) -> Result<(Vec<PreparedOp>, Option<usize>), CpuRenderError> {
    let mut shapes = shapes.into_iter();
    let mut shadows = shadows.into_iter();
    let mut layers = layers.into_iter();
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
                let paint = ShapePaint::new(scene, Some(paint), mapping)?;
                let stroke = if paint.visible() {
                    PreparedStroke::new(vector, origin, scale, clip, mapping)?
                } else {
                    None
                };
                PreparedOp::Stroke(stroke.map(|stroke| (stroke, paint)))
            }
            DrawCommand::DrawShape { .. } => {
                let shape = shapes.next().flatten();
                if open_layers.is_empty()
                    && let Some((shape, fill, _)) = shape
                    && let Some(area) = gradients::cache_area(scene, &shape, fill)
                    && largest_fill.is_none_or(|(_, size)| area > size)
                {
                    largest_fill = Some((ops.len(), area));
                }
                PreparedOp::Shape(shape)
            }
            DrawCommand::DrawShadow {
                caster: ShadowCaster::Shape { .. } | ShadowCaster::InnerShape { .. },
                ..
            } => PreparedOp::Shadow(shadows.next().flatten()),
            // Lowering turned every coverage shadow into masks.
            DrawCommand::DrawShadow { .. } => return Err(CpuRenderError::Unsupported),
            DrawCommand::PushLayer { .. } => {
                let layer = layers.next().ok_or(SceneError::InvalidLayer)?;
                open_layers.push(ops.len());
                PreparedOp::PushLayer {
                    pop_index: 0,
                    layer,
                }
            }
            DrawCommand::PopLayer => {
                let push_index = open_layers.pop().ok_or(SceneError::InvalidLayer)?;
                let here = ops.len();
                if let PreparedOp::PushLayer { pop_index, .. } = &mut ops[push_index] {
                    *pop_index = here;
                }
                PreparedOp::PopLayer
            }
            _ => PreparedOp::Other,
        };
        ops.push(op);
    }
    if !open_layers.is_empty() {
        return Err(SceneError::InvalidLayer.into());
    }
    Ok((ops, largest_fill.map(|(index, _)| index)))
}

/// `bytes` bytes of pixels, `height` rows of `width`, each holding `clear`.
fn cleared(
    width: u32,
    height: u32,
    bytes: usize,
    clear: [u8; 4],
) -> Result<Vec<u8>, CpuRenderError> {
    let mut pixels = Vec::new();
    pixels
        .try_reserve_exact(bytes)
        .map_err(|_| CpuRenderError::AllocationFailed {
            bytes: bytes as u64,
        })?;
    // One row of the clear color, copied to the others.
    let row = width as usize * 4;
    pixels.extend(std::iter::repeat_n(clear, width as usize).flatten());
    for _ in 1..height {
        pixels.extend_from_within(..row);
    }
    Ok(pixels)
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

const _: () = {
    const fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<CpuRenderer>();
};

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

    /// Renders `scene` into a frame of its viewport's physical extent without
    /// external textures.
    ///
    /// Any [`DrawCommand::DrawExternalTexture`] command in `scene` fails with
    /// [`CpuRenderError::Drawing`] holding
    /// [`SceneError::UnresolvedExternalTexture`]; use
    /// [`Self::render_with_external_textures`] when rendering scenes that
    /// embed host-owned textures.
    ///
    /// # Errors
    /// [`CpuRenderError::EmptyViewport`] for a viewport without physical pixels,
    /// [`CpuRenderError::Limit`] with [`LimitError::FrameSize`] beyond
    /// [`FrameImage::MAX_BYTES`], [`CpuRenderError::AllocationFailed`] when the
    /// frame's pixel buffer cannot be allocated,
    /// [`CpuRenderError::Drawing`] when vector, gradient, layer or external
    /// texture resolution fails,
    /// [`CpuRenderError::Shape`] when a shape cannot be prepared for the frame,
    /// [`CpuRenderError::InvalidReference`] for a command naming a resource its
    /// scene lacks and [`CpuRenderError::Unsupported`] for a command or sampling
    /// mode this renderer does not know. The retained vector coverage then stays
    /// as the last successful scene left it.
    pub fn render(&mut self, scene: &DisplayList) -> Result<FrameImage, CpuRenderError> {
        self.render_frame(scene, false, &NoExternalTextures)
    }

    /// Renders `scene` into a frame of its viewport's physical extent,
    /// resolving any [`DrawCommand::DrawExternalTexture`] commands through
    /// `resolver`.
    ///
    /// Every referenced [`ExternalTextureId`] (including commands inside
    /// skipped or zero-opacity layers) is validated and resolved **once**
    /// before vector preparation, output pixel allocation, or band-striped
    /// layer execution. Missing IDs fail with [`CpuRenderError::Drawing`]
    /// holding [`SceneError::UnresolvedExternalTexture`] without drawing
    /// placeholder pixels or modifying retained state.
    ///
    /// For screenshots/captures of scenes with external textures, serve
    /// captures synchronously with frozen UI state and correlated external
    /// snapshots rather than unsynchronized background readbacks.
    ///
    /// # Errors
    /// As for [`Self::render`], including [`CpuRenderError::Drawing`] holding
    /// [`SceneError::UnresolvedExternalTexture`] when `resolver` returns `None`
    /// for a referenced ID.
    pub fn render_with_external_textures(
        &mut self,
        scene: &DisplayList,
        resolver: &dyn ExternalTextureResolver,
    ) -> Result<FrameImage, CpuRenderError> {
        self.render_frame(scene, false, resolver)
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
        self.render_frame(scene, true, &NoExternalTextures)
    }

    /// Renders `scene` as an opaque surface while resolving any
    /// [`DrawCommand::DrawExternalTexture`] commands through `resolver`.
    ///
    /// Combines the opaque background clear of [`Self::render_opaque`] with
    /// the single-resolution external-texture contract of
    /// [`Self::render_with_external_textures`].
    ///
    /// # Errors
    /// As for [`Self::render_with_external_textures`].
    pub fn render_opaque_with_external_textures(
        &mut self,
        scene: &DisplayList,
        resolver: &dyn ExternalTextureResolver,
    ) -> Result<FrameImage, CpuRenderError> {
        self.render_frame(scene, true, resolver)
    }

    fn render_frame(
        &mut self,
        scene: &DisplayList,
        opaque: bool,
        resolver: &dyn ExternalTextureResolver,
    ) -> Result<FrameImage, CpuRenderError> {
        let viewport = scene.viewport();
        let extent = viewport.frame_extent();
        let (width, height) = (extent.width(), extent.height());
        if width == 0 || height == 0 || viewport.width() <= 0.0 || viewport.height() <= 0.0 {
            return Err(CpuRenderError::EmptyViewport);
        }
        let bytes = FrameImage::required_bytes(width, height).map_err(CpuRenderError::Limit)?;
        let mapping = FrameMapping::new(width, height, viewport)
            .map_err(|_| CpuRenderError::EmptyViewport)?;
        // What can be refused without covering anything is refused here,
        // before the retained coverage changes; a stroke is checked when it is
        // prepared.
        let layers = PreparedLayer::of_scene(scene, Some(&mapping))?;
        check_layer_budget(&layers)?;
        let Validated {
            shapes,
            shadows,
            external_textures,
        } = validate(scene, &mapping, resolver)?;
        let scene = self.vectors.prepare_fills(scene)?;
        let (ops, largest_fill) = operations(&scene, &mapping, shapes, shadows, layers)?;
        let background = scene.background();
        let clear = encoded(if opaque {
            [background.red(), background.green(), background.blue(), 1.0]
        } else {
            premultiplied(background)
        });
        let pixels = cleared(width, height, bytes, clear)?;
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
            external_textures: &external_textures,
        };
        let mut scratch = Vec::new();
        if largest_fill.is_none() {
            self.gradient = gradients::FillCache::default();
        }
        let cache = largest_fill.map(|index| (index, &mut self.gradient));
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
        self.serve_captures_with_external_textures(host, &NoExternalTextures)
    }

    /// Completes every capture job `host` lists while resolving any
    /// [`DrawCommand::DrawExternalTexture`] commands through `resolver`, and
    /// returns how many jobs completed.
    ///
    /// Captures with external textures must be served synchronously while UI
    /// state is frozen and `resolver` provides snapshots correlated with that
    /// frame (never synthetic placeholder pixels). Any unresolved texture
    /// completes that job with `CaptureError::Drawing` wrapping
    /// [`SceneError::UnresolvedExternalTexture`].
    pub fn serve_captures_with_external_textures<H: CaptureHost>(
        &mut self,
        host: &mut H,
        resolver: &dyn ExternalTextureResolver,
    ) -> usize {
        let mut completed = 0;
        for job in host.pending_captures() {
            let frame = host.capture_scene(&job).and_then(|scene| {
                self.render_with_external_textures(&scene, resolver)
                    .map_err(|error| H::Error::from(CaptureRenderError::from(error)))
            });
            if host.complete_capture(&job, frame) {
                completed += 1;
            }
        }
        completed
    }
}
