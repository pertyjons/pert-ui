#![doc = include_str!("../README.md")]
#[cfg(not(any(
    target_os = "linux",
    target_os = "windows",
    target_os = "macos",
    target_arch = "wasm32"
)))]
compile_error!(
    "pert-ui-wgpu supports Linux (Vulkan), Windows (DX12), macOS (Metal) and wasm32 (WebGPU) only; \
     there is no fallback backend for other targets"
);

#[cfg(test)]
pub(crate) fn noto_runtime() -> pert_ui_runtime::Runtime {
    pert_ui_runtime::Runtime::with_fonts(
        pert_ui_runtime::FontSource::fixed(
            pert_ui_runtime::FontData::from_static(pert_ui_noto::SANS),
            pert_ui_runtime::FontData::from_static(pert_ui_noto::SANS_MONO),
        )
        .expect("bundled Noto fonts are valid"),
    )
}

#[cfg(test)]
mod cpu_parity;
mod gradients;
mod layers;
#[cfg(test)]
mod native_smoke;
#[cfg(test)]
mod pass_timing_probe;
#[cfg(test)]
mod realtime_probe;
mod retained;
mod shadows;
mod shapes;
mod strokes;
mod textures;

use pert_ui_scene::{
    Color, DisplayList, DrawCommand, ImageSampling, MaskBlend, MaskImage, PhysicalExtent,
    QuarterTurn, RasterImage,
};
use retained::{RetainedGeometry, changed_bytes};
use std::{cell::RefCell, collections::HashMap, rc::Rc, sync::Arc, time::Duration};

// What a run of vertices samples: nothing, a mask, or an image with a filter.
// Indices refer to the prepared scene's deduplicated resource tables. A run of
// shapes is a range of records in the shape buffer instead of vertices. A
// stroke's vertices read the coverage page of the given index.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Source {
    Fill,
    Shape,
    GradientShape,
    Shadow,
    Stroke(u32),
    GradientStroke(u32),
    Mask(usize),
    SquaredMask(usize),
    GradientSquaredMask(usize),
    GradientMask(usize),
    TextMask(usize),
    GradientTextMask(usize),
    Image { index: usize, filter: usize },
    Layer(usize),
}
impl Source {
    // Whether a batch of this source counts shape records, not vertices.
    const fn counts_records(self) -> bool {
        matches!(self, Self::Shape | Self::GradientShape)
    }
    // Whether a batch of this source counts shadow records, not vertices.
    const fn counts_shadows(self) -> bool {
        matches!(self, Self::Shadow)
    }
}
/// The optional device features the renderer asks for, where the adapter has
/// them: rows aligned only to the texel size in texture-to-buffer copies,
/// which let a capture read back exactly its pixels. Its tests also take timestamp queries, for the
/// pass timing probe. No drawing depends on either.
#[cfg(not(test))]
fn device_features(adapter: &wgpu::Adapter) -> wgpu::Features {
    adapter.features() & wgpu::Features::UNRESTRICTED_BYTES_PER_ROW
}
#[cfg(test)]
fn device_features(adapter: &wgpu::Adapter) -> wgpu::Features {
    adapter.features()
        & (wgpu::Features::UNRESTRICTED_BYTES_PER_ROW | wgpu::Features::TIMESTAMP_QUERY)
}
/// The bytes per row of a capture read-back buffer for `width` 4-byte pixels:
/// the pixels alone where the device copies unpadded rows, and padded to
/// [`wgpu::COPY_BYTES_PER_ROW_ALIGNMENT`] otherwise.
#[cfg(not(target_arch = "wasm32"))]
fn readback_row_bytes(width: u32, unrestricted: bool) -> usize {
    let pixels = width as usize * 4;
    if unrestricted {
        pixels
    } else {
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize;
        pixels.div_ceil(align) * align
    }
}
/// A capture's RGBA bytes from its mapped read-back buffer, whose `height`
/// rows of `width` 4-byte pixels each start `row_bytes` apart; `swap` turns
/// BGRA pixels into RGBA.
#[cfg(not(target_arch = "wasm32"))]
fn unpack_readback(
    mapped: &[u8],
    width: u32,
    height: u32,
    row_bytes: usize,
    swap: bool,
) -> Vec<u8> {
    let pixels = width as usize * 4;
    let frame = pixels * height as usize;
    if row_bytes == pixels && !swap {
        // Unpadded RGBA rows are already the frame.
        return mapped[..frame].to_vec();
    }
    let mut rgba = Vec::with_capacity(frame);
    for row in mapped.chunks(row_bytes).take(height as usize) {
        let row = &row[..pixels];
        if swap {
            for pixel in row.as_chunks::<4>().0 {
                rgba.extend_from_slice(&[pixel[2], pixel[1], pixel[0], pixel[3]]);
            }
        } else {
            rgba.extend_from_slice(row);
        }
    }
    rgba
}
// Tracks the active pipeline and dynamic gradient offset within one render
// pass so consecutive batches skip redundant state calls.
#[derive(Clone, Copy, Eq, PartialEq)]
enum ActivePipeline {
    Fill,
    Shape,
    GradientShape,
    Shadow,
    Layer,
    Stroke,
    GradientStroke,
    Mask,
    GradientMask,
    SquaredMask,
    GradientSquaredMask,
    TextMask,
    GradientTextMask,
    Image,
}

#[derive(Default)]
struct PassState {
    pipeline: Option<ActivePipeline>,
    gradient_offset: Option<u32>,
}

impl PassState {
    fn set_pipeline<'a>(
        &mut self,
        pass: &mut wgpu::RenderPass<'a>,
        kind: ActivePipeline,
        pipeline: &'a wgpu::RenderPipeline,
    ) {
        if self.pipeline != Some(kind) {
            pass.set_pipeline(pipeline);
            self.pipeline = Some(kind);
            // Changing pipeline may change group 0's layout or overwrite
            // group 1, so re-bind group 1 on the next gradient draw.
            self.gradient_offset = None;
        }
    }

    fn set_gradients<'a>(
        &mut self,
        pass: &mut wgpu::RenderPass<'a>,
        binding: &'a wgpu::BindGroup,
        offset: u32,
    ) {
        if self.gradient_offset != Some(offset) {
            pass.set_bind_group(1, binding, &[offset]);
            self.gradient_offset = Some(offset);
        }
    }
}

/// Packs the four corner kinds of `boundary` into two bits each (0 square,
/// 1 round, 2 cut), clockwise from top-left, matching `shaders/sdf.wgsl`.
fn pack_corner_kinds(boundary: &pert_ui_scene::Boundary) -> Result<u32, RenderError> {
    let mut packed = 0u32;
    for (index, corner) in boundary.corners().iter().enumerate() {
        let kind = match corner.kind() {
            pert_ui_scene::CornerKind::Square => 0,
            pert_ui_scene::CornerKind::Round => 1,
            pert_ui_scene::CornerKind::Cut => 2,
            _ => {
                return Err(RenderError::UnsupportedGraphics(
                    "unknown corner kind".into(),
                ));
            }
        };
        packed |= kind << (2 * index);
    }
    Ok(packed)
}

/// Appends `batch` to `batches`, merging it with the previous batch when both
/// share the same source and contiguous range.
fn push_batch(batches: &mut Vec<Batch>, batch: Batch) {
    if let Some(last) = batches.last_mut()
        && last.source == batch.source
        && last.range.end == batch.range.start
    {
        last.range.end = batch.range.end;
    } else {
        batches.push(batch);
    }
}

/// Uploads the changed byte range of `after` relative to `before` into `slot`,
/// growing the GPU buffer geometrically up to `max` when needed. Returns
/// `(replaced, uploaded_bytes)`.
#[allow(clippy::too_many_arguments)]
fn upload_retained_buffer(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    slot: &mut Option<wgpu::Buffer>,
    label: &str,
    usage: wgpu::BufferUsages,
    before: &[u8],
    after: &[u8],
    max: u64,
) -> (bool, usize) {
    if after.is_empty() {
        return (false, 0);
    }
    let mut upload = changed_bytes(before, after);
    let required = after.len() as u64;
    let replaced = slot.as_ref().is_none_or(|buffer| buffer.size() < required);
    if replaced {
        let capacity = required
            .checked_next_power_of_two()
            .unwrap_or(required)
            .min(max)
            .max(required);
        upload = 0..after.len();
        *slot = Some(device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: capacity,
            usage: usage | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }));
    }
    let uploaded = upload.len();
    if let Some(buffer) = slot.as_ref()
        && !upload.is_empty()
    {
        queue.write_buffer(buffer, upload.start as u64, &after[upload]);
    }
    (replaced, uploaded)
}

#[derive(Clone, Debug, PartialEq)]
struct Batch {
    range: std::ops::Range<u32>,
    source: Source,
}

/// Failure in hardware setup, scene preparation, command submission or surface
/// recovery.
///
/// [`RenderError::Limit`] and [`RenderError::Unconfigured`] are fixable by the
/// host or its content and leave the renderer usable; the other variants report
/// missing capabilities or genuine GPU failures.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum RenderError {
    /// Vector fallback could not flatten or rasterize the supplied geometry,
    /// or a stroke could not be prepared, with the errors of [`pert_ui_scene::PreparedStroke::new`].
    #[error(transparent)]
    Drawing(#[from] pert_ui_scene::SceneError),
    /// A surface, capture or scene exceeds a documented budget or a device limit.
    ///
    /// The renderer stays usable: resize to a smaller extent or submit a smaller
    /// scene. The next successful scene is prepared from scratch.
    #[error(transparent)]
    Limit(#[from] LimitError),
    /// A shape command could not be prepared for the frame: its geometry
    /// lies outside the range a renderer evaluates, or it is malformed.
    #[error(transparent)]
    Shape(#[from] pert_ui_scene::ShapePrepareError),
    /// The renderer has no nonzero surface extent: it was created at zero size
    /// or last resized to zero. A nonzero [`Renderer::resize`] configures it.
    #[error("the surface has no nonzero extent to render into")]
    Unconfigured,
    /// The required hardware adapter, format or capability is unavailable, or a
    /// scene uses a drawing command or sampling mode this adapter does not know.
    #[error("unsupported graphics configuration: {0}")]
    UnsupportedGraphics(String),
    /// Device creation, pipeline validation, read-back or an internal scene
    /// invariant failed.
    #[error("graphics operation failed: {0}")]
    Graphics(String),
    /// Native presentation surface creation or recovery failed.
    #[error("presentation surface failed: {0}")]
    Surface(String),
}

/// Presentation limits are shared with the CPU renderer and the facade, so
/// they are defined in `pert-ui-runtime` and re-exported here unchanged.
pub use pert_ui_scene::{LimitError, ResourceKind};

/// Asynchronous GPU notification. Marshal to the owning UI/event-loop thread.
/// The callback can run on driver threads; it must not touch live UI handles.
#[derive(Clone, Debug)]
pub enum Notice {
    /// Device loss requiring recreation of the adapter and all GPU resources.
    Lost(String),
    /// Uncaptured GPU validation/allocation/internal error; stop presentation.
    Error(String),
}
/// Surface acquisition/presentation outcome for the host's bounded recovery policy.
///
/// Every variant except `Presented` asks the host to act; discarding it loses
/// that recovery step.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[must_use = "a frame that was not presented needs the host's recovery step"]
pub enum Frame {
    /// Frame submitted and queued for presentation.
    Presented,
    /// Transient acquisition failure; defer a bounded retry.
    /// An unclassified validation/device-loss result also takes this path so the
    /// host can process the accompanying error/loss notification before retrying.
    Retry,
    /// Pause until a native visibility/exposure notification; do not poll.
    /// Also returned while the renderer has no nonzero extent, without touching
    /// the surface: resume after a nonzero [`Renderer::resize`].
    Occluded,
    /// Recreate the native surface before a bounded retry.
    Recreate,
}

// The pipelines of one surface format, bound to the device-wide texture caches.
#[derive(Clone)]
struct Pipelines {
    fill: wgpu::RenderPipeline,
    shapes: shapes::Pipeline,
    shadows: shadows::Pipeline,
    layers: layers::Pipeline,
    strokes: strokes::Pipelines,
    masks: textures::Textures<MaskImage>,
    images: textures::Textures<RasterImage>,
}
// Device-wide state every renderer made from one `Renderer::new` shares: the
// texture caches of both resource kinds, whatever their surfaces' formats, and
// the pipelines of each surface format.
struct Shared {
    masks: Rc<textures::Shared<MaskImage>>,
    images: Rc<textures::Shared<RasterImage>>,
    pipelines: RefCell<HashMap<wgpu::TextureFormat, Pipelines>>,
}
impl Shared {
    #[cfg(not(target_arch = "wasm32"))]
    fn new(device: &wgpu::Device) -> Result<Self, RenderError> {
        let error_scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let masks = Rc::new(textures::Shared::new(device, &textures::MASKS));
        let images = Rc::new(textures::Shared::new(device, &textures::IMAGES));
        if let Some(error) = pollster::block_on(error_scope.pop()) {
            return Err(RenderError::Graphics(error.to_string()));
        }
        Ok(Self {
            masks,
            images,
            pipelines: RefCell::default(),
        })
    }
    #[cfg(target_arch = "wasm32")]
    async fn new_async(device: &wgpu::Device) -> Result<Self, RenderError> {
        let error_scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let masks = Rc::new(textures::Shared::new(device, &textures::MASKS));
        let images = Rc::new(textures::Shared::new(device, &textures::IMAGES));
        if let Some(error) = error_scope.pop().await {
            return Err(RenderError::Graphics(error.to_string()));
        }
        Ok(Self {
            masks,
            images,
            pipelines: RefCell::default(),
        })
    }
    // The pipelines of `format`, created on first use.
    #[cfg(not(target_arch = "wasm32"))]
    fn pipelines(
        &self,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
    ) -> Result<Pipelines, RenderError> {
        if let Some(cached) = self.pipelines.borrow().get(&format) {
            return Ok(cached.clone());
        }
        let created = create_pipelines(device, format, self)?;
        self.pipelines.borrow_mut().insert(format, created.clone());
        Ok(created)
    }
    #[cfg(target_arch = "wasm32")]
    async fn pipelines_async(
        &self,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
    ) -> Result<Pipelines, RenderError> {
        if let Some(cached) = self.pipelines.borrow().get(&format) {
            return Ok(cached.clone());
        }
        let created = create_pipelines_async(device, format, self).await?;
        self.pipelines.borrow_mut().insert(format, created.clone());
        Ok(created)
    }
}

/// Hardware adapter for the backend-independent [`DisplayList`] contract.
///
/// Owns GPU resources and a native surface, but no event loop, UI runtime or timers.
/// The standalone `pert-ui` facade selects this adapter automatically. Advanced
/// hosts may integrate it directly. Only this explicit backend crate exposes wgpu
/// surface interop; the runtime and ordinary facade APIs contain no wgpu types.
/// A stroke is covered on the GPU: it is prepared with
/// [`pert_ui_scene::PreparedStroke`], which flattens its curves, into
/// segment records, one quad per
/// segment writes its coverage into the stroke's region of a half-float
/// coverage page in a pass before the scene's, and the scene pass draws the
/// stroke's covered tiles from that page. No mask is rasterized or uploaded
/// for it, and the pages keep their coverage while the frame's strokes do
/// not change. Fills use a retained CPU coverage fallback; original paths stay in the public scene. A
/// [`DrawCommand::DrawShape`] is prepared with
/// [`pert_ui_scene::PreparedShape`] into fixed-size records of a storage
/// buffer, each drawn as an instanced quad whose fragment stage evaluates the
/// reference coverage formulas: one record over the span for an arc or a
/// triangle or a small rectangle, and for a rectangle with a large
/// [`pert_ui_scene::PreparedShape::solid_box`] the strips around it, while
/// the box itself has one color and is drawn as a quad of the fill pipeline,
/// without evaluation. Consecutive shapes without such a box are one draw.
/// A shape's records are in frame pixels, so they are encoded again when the
/// surface's extent changes, also for an unchanged scene. Unchanged command slots reuse encoded vertices. Changed byte
/// ranges upload into a retained buffer, whose capacity grows geometrically.
/// Insertions/reordering may invalidate later slots; viewport changes invalidate
/// all geometry. Composition, comparison and CPU byte assembly remain scene-linear.
/// Empty scenes release obsolete coverage while retaining buffer capacity.
///
/// # Host integration
///
/// A direct host owns the event loop and the recovery policy. It forwards
/// [`Notice`]s from the driver-thread callback to its UI thread, handles them
/// before the next frame, and acts on every [`Frame`] and [`RenderError`]. The
/// sketch below is generic over the host's owned window handle, such as an
/// `Arc` of a winit window:
///
/// ```no_run
/// use pert_ui_scene::{DisplayList, PhysicalExtent};
/// use pert_ui_wgpu::{Frame, Notice, RenderError, Renderer};
/// use std::sync::mpsc::{Receiver, Sender};
///
/// /// What the host's event loop does after one redraw attempt.
/// enum Next {
///     /// Presented; wait for the next change.
///     Idle,
///     /// Schedule a bounded, delayed retry; never spin.
///     RetryLater,
///     /// Wait for a visibility or resize event; do not poll.
///     WaitForExposure,
///     /// Rebuild the renderer and every surface made from it.
///     RebuildDevice,
///     /// Stop presenting and report the failure.
///     Stop(String),
/// }
///
/// fn create<W>(window: W, extent: PhysicalExtent, notices: Sender<Notice>)
///     -> Result<Renderer, RenderError>
/// where
///     W: Into<wgpu::SurfaceTarget<'static>>,
/// {
///     // Runs on driver threads: only forward. A real host also wakes its
///     // event loop here, for example through an event-loop proxy.
///     Renderer::new(window, extent, move |notice| {
///         let _ = notices.send(notice);
///     })
/// }
///
/// fn redraw<W>(
///     renderer: &mut Renderer,
///     window: &W,
///     notices: &Receiver<Notice>,
///     scene: DisplayList,
/// ) -> Next
/// where
///     W: Clone + Into<wgpu::SurfaceTarget<'static>>,
/// {
///     for notice in notices.try_iter() {
///         match notice {
///             Notice::Lost(_) => return Next::RebuildDevice,
///             Notice::Error(message) => return Next::Stop(message),
///         }
///     }
///     // A real host passes its compositor hook, such as winit's
///     // `pre_present_notify`, instead of the empty closure.
///     match renderer.render(scene, || {}) {
///         Ok(Frame::Presented) => Next::Idle,
///         Ok(Frame::Retry) => Next::RetryLater,
///         Ok(Frame::Occluded) => Next::WaitForExposure,
///         Ok(Frame::Recreate) => match renderer.recreate(window.clone()) {
///             Ok(()) => Next::RetryLater,
///             Err(error) => Next::Stop(error.to_string()),
///         },
///         // Fixable by the content: keep the renderer and show a smaller scene.
///         Err(RenderError::Limit(limit)) => Next::Stop(format!("scene too large: {limit}")),
///         Err(error) => Next::Stop(error.to_string()),
///     }
/// }
/// ```
pub struct Renderer {
    #[cfg_attr(
        target_arch = "wasm32",
        expect(
            dead_code,
            reason = "retained for multi-surface sharing on native targets"
        )
    )]
    shared: Rc<Shared>,
    instance: wgpu::Instance,
    surface: wgpu::Surface<'static>,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    // The surface's format and presentation policy; its size is the last
    // configured extent and meaningful only while `extent` is `Some`.
    config: wgpu::SurfaceConfiguration,
    // The sRGB attachment view format rendered into (`config.format` on native
    // surfaces; an sRGB view format on WebGPU canvases whose swapchain format
    // is linear).
    render_format: wgpu::TextureFormat,
    // The configured nonzero extent, `None` until the first nonzero resize and
    // after a resize to zero.
    extent: Option<PhysicalExtent>,
    pipelines: Pipelines,
    vertices: Option<wgpu::Buffer>,
    // The storage buffer of shape records and its binding.
    records: Option<(wgpu::Buffer, wgpu::BindGroup)>,
    // The storage buffer of shadow records and its binding.
    shadow_records: Option<(wgpu::Buffer, wgpu::BindGroup)>,
    // The storage buffer of layer composite records and its binding.
    layer_records: Option<(wgpu::Buffer, wgpu::BindGroup)>,
    // The coverage pages and record buffers of the frame's strokes.
    gradients: gradients::Table,
    atlas: strokes::Atlas,
    layer_atlas: layers::Atlas,
    scene: Option<DisplayList>,
    // The frame mapping `scene` was prepared for.
    mapping: Option<pert_ui_scene::FrameMapping>,
    rasterizer: pert_ui_scene::VectorRasterizer,
    encoded: RetainedGeometry,
}

/// Shows the configured surface extent, not the device, surface or retained
/// geometry.
impl std::fmt::Debug for Renderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Renderer")
            .field("extent", &self.extent)
            .finish_non_exhaustive()
    }
}

// The backend each supported platform enables; the crate root rejects other
// targets at compile time.
fn backend() -> wgpu::Backends {
    #[cfg(target_os = "linux")]
    {
        wgpu::Backends::VULKAN
    }
    #[cfg(target_os = "windows")]
    {
        wgpu::Backends::DX12
    }
    #[cfg(target_os = "macos")]
    {
        wgpu::Backends::METAL
    }
    #[cfg(target_arch = "wasm32")]
    {
        wgpu::Backends::BROWSER_WEBGPU
    }
}

fn acquired(texture: wgpu::CurrentSurfaceTexture) -> Result<(wgpu::SurfaceTexture, bool), Frame> {
    match texture {
        wgpu::CurrentSurfaceTexture::Success(frame) => Ok((frame, false)),
        wgpu::CurrentSurfaceTexture::Suboptimal(frame) => Ok((frame, true)),
        wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Outdated => {
            Err(Frame::Retry)
        }
        wgpu::CurrentSurfaceTexture::Occluded => Err(Frame::Occluded),
        wgpu::CurrentSurfaceTexture::Lost => Err(Frame::Recreate),
        wgpu::CurrentSurfaceTexture::Validation => {
            // wgpu reports both validation and acquisition-time device loss here,
            // delivering the precise cause through callbacks. Let the host consume
            // Notice before its bounded delayed retry, rather than exiting first.
            Err(Frame::Retry)
        }
    }
}

// Rejects an extent beyond the device's 2D texture dimension.
fn check_extent(device: &wgpu::Device, width: u32, height: u32) -> Result<(), LimitError> {
    let max = device.limits().max_texture_dimension_2d;
    if width > max || height > max {
        return Err(LimitError::SurfaceExtent { width, height, max });
    }
    Ok(())
}

#[cfg(test)]
mod acquisition_tests {
    use super::*;

    #[test]
    fn acquisition_device_error_allows_notification_before_retry() {
        assert!(matches!(
            acquired(wgpu::CurrentSurfaceTexture::Validation),
            Err(Frame::Retry)
        ));
        assert!(matches!(
            acquired(wgpu::CurrentSurfaceTexture::Occluded),
            Err(Frame::Occluded)
        ));
        assert!(matches!(
            acquired(wgpu::CurrentSurfaceTexture::Lost),
            Err(Frame::Recreate)
        ));
    }
}

// The compositor contract applies only to presentation. Captures always retain
// linear-premultiplied RGB before sRGB encoding, independently of the window.
#[derive(Clone, Copy)]
enum Destination {
    Opaque,
    Premultiplied,
}
impl Destination {
    fn clear(self, color: Color) -> wgpu::Color {
        let [r, g, b, a] = color.channels().map(f64::from);
        match self {
            Self::Opaque => wgpu::Color { r, g, b, a: 1.0 },
            Self::Premultiplied => wgpu::Color {
                r: r * a,
                g: g * a,
                b: b * a,
                a,
            },
        }
    }
}
fn surface_alpha(
    modes: &[wgpu::CompositeAlphaMode],
) -> Result<wgpu::CompositeAlphaMode, RenderError> {
    [
        wgpu::CompositeAlphaMode::Opaque,
        wgpu::CompositeAlphaMode::PreMultiplied,
    ]
    .into_iter()
    .find(|mode| modes.contains(mode))
    .ok_or_else(|| {
        RenderError::UnsupportedGraphics(
            "surface supports neither opaque nor premultiplied alpha".into(),
        )
    })
}

impl Renderer {
    /// How long [`Renderer::render_offscreen`] waits for the GPU in total
    /// before it reports a read-back timeout: five seconds.
    ///
    /// The time starts when the capture's commands are submitted, so it bounds
    /// only the GPU work and the mapping of the read-back buffer. Preparing
    /// the scene on the CPU, which rasterizes vector content and uploads
    /// changed data, happens before that and does not count against it.
    pub const READBACK_TIMEOUT: Duration = Duration::from_secs(5);

    /// The most bytes of coverage pages one frame's strokes may use: 128
    /// MiB. A stroke takes a box of whole pixels around
    /// it in a page; a page holds two bytes per pixel, is at least 2048
    /// pixels a side and never smaller than the surface, and is counted
    /// whole. The first page is always allowed, so a surface whose own
    /// page is larger than this still draws strokes; a further page beyond
    /// the budget is refused with [`LimitError::StrokeCoverage`].
    pub const STROKE_COVERAGE_BUDGET: u64 = strokes::COVERAGE_BUDGET;

    /// Byte budget for isolated layer atlas textures (256 MiB); scenes
    /// exceeding it fail with [`LimitError::LayerBudget`].
    ///
    /// Layers are packed per nesting depth into 64-pixel-aligned pages capped
    /// at the frame extent per axis. Sibling layers at the same depth do not
    /// alias atlas pixels, so their packed areas sum toward this budget.
    pub const LAYER_BUDGET: u64 = layers::LAYER_BUDGET;

    /// Creates a hardware renderer for an owned native surface target.
    ///
    /// Pass an owned target (typically an `Arc` window) so wgpu can retain its
    /// lifetime safely. Use the target platform's main thread. The notification
    /// callback must remain valid until GPU teardown; discard notifications after
    /// the owning event loop exits. No software or legacy backend fallback occurs.
    ///
    /// `extent` is the surface's size in physical pixels, as the host's window
    /// reports it. An [empty](PhysicalExtent::is_empty) extent leaves the surface
    /// unconfigured until a nonzero [`resize`](Self::resize); meanwhile [`render`](Self::render) returns
    /// [`Frame::Occluded`] and [`render_offscreen`](Self::render_offscreen)
    /// fails with [`RenderError::Unconfigured`].
    ///
    /// The device's maximum texture dimension is the adapter's own, so surfaces
    /// and resources as large as the hardware supports are accepted; other
    /// limits are wgpu's defaults.
    ///
    /// # Errors
    /// [`RenderError::UnsupportedGraphics`] without a compatible hardware
    /// adapter or an sRGB surface format, [`RenderError::Graphics`] for device
    /// or pipeline validation failures, and [`RenderError::Limit`] for a nonzero
    /// size beyond the device's texture dimension. A surface must support opaque
    /// (preferred) or premultiplied compositor alpha; other alpha policies are
    /// rejected. Opaque presentation retains background RGB with alpha one;
    /// premultiplied presentation scales background RGB by its alpha.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn new(
        target: impl Into<wgpu::SurfaceTarget<'static>>,
        extent: PhysicalExtent,
        notify: impl Fn(Notice) + Send + Sync + 'static,
    ) -> Result<Self, RenderError> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: backend(),
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let surface = instance
            .create_surface(target)
            .map_err(|e| RenderError::UnsupportedGraphics(e.to_string()))?;
        // Enumerate compatible hardware rather than accepting a CPU fallback selected
        // by a driver. Prefer integrated hardware for this modest GUI workload.
        let mut adapters = pollster::block_on(instance.enumerate_adapters(backend()));
        adapters.retain(|adapter| {
            matches!(
                adapter.get_info().device_type,
                wgpu::DeviceType::IntegratedGpu | wgpu::DeviceType::DiscreteGpu
            ) && adapter.is_surface_supported(&surface)
        });
        adapters.sort_by_key(|adapter| {
            adapter.get_info().device_type != wgpu::DeviceType::IntegratedGpu
        });
        let adapter = adapters.into_iter().next().ok_or_else(|| {
            RenderError::UnsupportedGraphics(
                "no compatible integrated/discrete hardware adapter on the selected backend".into(),
            )
        })?;
        let (config, render_format) =
            surface_configuration(&surface, &adapter, extent.width(), extent.height())?;
        // Surfaces spanning several monitors and large images need the hardware's
        // texture dimension, not the portable 8192 default.
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("pert-ui device"),
            required_features: device_features(&adapter),
            required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
            ..Default::default()
        }))
        .map_err(|e| RenderError::Graphics(e.to_string()))?;
        let notify = Arc::new(notify);
        let errors = notify.clone();
        device.on_uncaptured_error(Arc::new(move |error: wgpu::Error| {
            errors(Notice::Error(error.to_string()))
        }));
        device.set_device_lost_callback(move |reason, message| {
            if reason != wgpu::DeviceLostReason::Destroyed {
                notify(Notice::Lost(message));
            }
        });
        let shared = Rc::new(Shared::new(&device)?);
        let pipelines = shared.pipelines(&device, render_format)?;
        let mut renderer = Self {
            shared,
            instance,
            surface,
            adapter,
            device,
            queue,
            config,
            render_format,
            extent: None,
            pipelines,
            vertices: None,
            records: None,
            shadow_records: None,
            layer_records: None,
            gradients: Default::default(),
            atlas: Default::default(),
            layer_atlas: Default::default(),
            mapping: None,
            scene: None,
            rasterizer: Default::default(),
            encoded: Default::default(),
        };
        renderer.resize(extent)?;
        Ok(renderer)
    }

    /// Creates a WebGPU renderer asynchronously for a browser canvas target.
    ///
    /// Uses `wgpu`'s `BROWSER_WEBGPU` backend and configures an sRGB attachment
    /// view format (`view_formats` when the canvas format itself is linear).
    ///
    /// # Errors
    /// [`RenderError::UnsupportedGraphics`] when WebGPU or a compatible canvas
    /// format is unavailable, [`RenderError::Graphics`] for device or pipeline
    /// validation failures, and [`RenderError::Limit`] for a nonzero extent
    /// exceeding the device's texture dimension.
    #[cfg(target_arch = "wasm32")]
    pub async fn new_web(
        target: impl Into<wgpu::SurfaceTarget<'static>>,
        extent: PhysicalExtent,
        notify: impl Fn(Notice) + Send + Sync + 'static,
    ) -> Result<Self, RenderError> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: backend(),
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let surface = instance
            .create_surface(target)
            .map_err(|e| RenderError::UnsupportedGraphics(e.to_string()))?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
                ..Default::default()
            })
            .await
            .map_err(|e| RenderError::UnsupportedGraphics(e.to_string()))?;
        let (config, render_format) =
            surface_configuration(&surface, &adapter, extent.width(), extent.height())?;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("pert-ui webgpu device"),
                required_features: device_features(&adapter),
                required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
                ..Default::default()
            })
            .await
            .map_err(|e| RenderError::Graphics(e.to_string()))?;
        let notify = Arc::new(notify);
        let errors = notify.clone();
        device.on_uncaptured_error(Arc::new(move |error: wgpu::Error| {
            errors(Notice::Error(error.to_string()))
        }));
        device.set_device_lost_callback(move |reason, message| {
            if reason != wgpu::DeviceLostReason::Destroyed {
                notify(Notice::Lost(message));
            }
        });
        let shared = Rc::new(Shared::new_async(&device).await?);
        let pipelines = shared.pipelines_async(&device, render_format).await?;
        let mut renderer = Self {
            shared,
            instance,
            surface,
            adapter,
            device,
            queue,
            config,
            render_format,
            extent: None,
            pipelines,
            vertices: None,
            records: None,
            shadow_records: None,
            layer_records: None,
            gradients: Default::default(),
            atlas: Default::default(),
            layer_atlas: Default::default(),
            mapping: None,
            scene: None,
            rasterizer: Default::default(),
            encoded: Default::default(),
        };
        renderer.resize(extent)?;
        Ok(renderer)
    }

    /// The configured surface extent in physical pixels, or `None` while the
    /// renderer has no nonzero extent (created at zero size or last resized to
    /// zero).
    #[must_use]
    pub fn extent(&self) -> Option<PhysicalExtent> {
        self.extent
    }

    /// Configures the surface for a physical-pixel extent.
    ///
    /// An [empty](PhysicalExtent::is_empty) extent unconfigures the renderer
    /// rather than the surface: until the next nonzero resize, [`render`](Self::render) returns
    /// [`Frame::Occluded`] without acquiring a frame, and
    /// [`render_offscreen`](Self::render_offscreen) fails with
    /// [`RenderError::Unconfigured`].
    ///
    /// # Errors
    /// [`RenderError::Limit`] with [`LimitError::SurfaceExtent`] when a dimension
    /// exceeds the device's texture dimension; the previous configuration stays.
    /// Asynchronous GPU failures are delivered to the startup notification
    /// callback.
    pub fn resize(&mut self, extent: PhysicalExtent) -> Result<(), RenderError> {
        if extent.is_empty() {
            self.extent = None;
            return Ok(());
        }
        check_extent(&self.device, extent.width(), extent.height())?;
        self.config.width = extent.width();
        self.config.height = extent.height();
        self.surface.configure(&self.device, &self.config);
        self.extent = Some(extent);
        Ok(())
    }

    /// Recreates a lost surface using an owned target, retaining device resources.
    /// The host controls retry bounds and must not call this with a frame in flight.
    /// An unconfigured renderer stays unconfigured until a nonzero resize.
    ///
    /// # Errors
    /// Returns [`RenderError::Surface`] when the surface cannot be created from
    /// `target` or no longer supports the selected format or alpha policy. The
    /// prior surface and configuration remain owned on rejection.
    pub fn recreate(
        &mut self,
        target: impl Into<wgpu::SurfaceTarget<'static>>,
    ) -> Result<(), RenderError> {
        let surface = self
            .instance
            .create_surface(target)
            .map_err(|e| RenderError::Surface(e.to_string()))?;
        let capabilities = surface.get_capabilities(&self.adapter);
        if !capabilities.formats.contains(&self.config.format) {
            return Err(RenderError::Surface(
                "recreated surface no longer supports the selected format".into(),
            ));
        }
        if !capabilities.alpha_modes.contains(&self.config.alpha_mode) {
            return Err(RenderError::Surface(
                "recreated surface no longer supports the selected alpha policy".into(),
            ));
        }
        self.surface = surface;
        if self.extent.is_some() {
            self.surface.configure(&self.device, &self.config);
        }
        Ok(())
    }

    fn presentation_destination(&self) -> Destination {
        match self.config.alpha_mode {
            wgpu::CompositeAlphaMode::Opaque => Destination::Opaque,
            _ => Destination::Premultiplied,
        }
    }

    fn encode(
        &self,
        view: &wgpu::TextureView,
        destination: Destination,
    ) -> Result<wgpu::CommandEncoder, RenderError> {
        let mut encoder = self.device.create_command_encoder(&Default::default());
        // The strokes' coverage, in passes of its own before the scene's.
        self.atlas
            .encode(&mut encoder, &self.pipelines.strokes, &self.encoded.strokes)?;
        // Isolated layers in post-order (deepest depth down to 1) so the root
        // surface pass is never split or reloaded.
        for depth in (1..=self.encoded.max_layer_depth).rev() {
            for (page_id, spec) in self.layer_atlas.page_specs().iter().enumerate() {
                if spec.depth != depth {
                    continue;
                }
                let page_view = self.layer_atlas.page_view(page_id)?;
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("pert-ui isolated layer"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: page_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
                if let Some(vertices) = &self.vertices {
                    pass.set_vertex_buffer(0, vertices.slice(..));
                }
                let mut state = PassState::default();
                for layer in self
                    .encoded
                    .layer_passes
                    .iter()
                    .filter(|l| l.depth == depth && l.page_id == page_id)
                {
                    let [sx, sy, sw, sh] = layer.scissor;
                    pass.set_scissor_rect(sx, sy, sw, sh);
                    let grad_offset = layer
                        .gradient_slot
                        .saturating_mul(self.gradients.offset_stride());
                    for batch in &layer.batches {
                        self.draw_batch(&mut pass, &mut state, batch, grad_offset)?;
                    }
                }
            }
        }
        let clear = destination.clear(
            self.scene
                .as_ref()
                .map_or(Color::BACKGROUND, DisplayList::background),
        );
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("pert-ui scene"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            if let Some(vertices) = &self.vertices {
                pass.set_vertex_buffer(0, vertices.slice(..));
            }
            let mut state = PassState::default();
            for batch in &self.encoded.batches {
                self.draw_batch(&mut pass, &mut state, batch, 0)?;
            }
        }
        Ok(encoder)
    }

    /// Draws one batch of the prepared scene into a render pass.
    fn draw_batch<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        state: &mut PassState,
        batch: &Batch,
        gradient_offset: u32,
    ) -> Result<(), RenderError> {
        let pipelines = &self.pipelines;
        match batch.source {
            Source::Shape | Source::GradientShape => {
                let (_, records) = self
                    .records
                    .as_ref()
                    .ok_or_else(|| RenderError::Graphics("shape records are missing".into()))?;
                if batch.source == Source::GradientShape {
                    state.set_pipeline(
                        pass,
                        ActivePipeline::GradientShape,
                        &pipelines.shapes.gradient_pipeline,
                    );
                    state.set_gradients(pass, self.gradients.binding()?, gradient_offset);
                } else {
                    state.set_pipeline(pass, ActivePipeline::Shape, &pipelines.shapes.pipeline);
                }
                pass.set_bind_group(0, records, &[]);
                // One triangle-strip quad per record, in the batch's record range.
                pass.draw(0..4, batch.range.clone());
                return Ok(());
            }
            Source::Shadow => {
                let (_, records) = self
                    .shadow_records
                    .as_ref()
                    .ok_or_else(|| RenderError::Graphics("shadow records are missing".into()))?;
                state.set_pipeline(pass, ActivePipeline::Shadow, &pipelines.shadows.pipeline);
                pass.set_bind_group(0, records, &[]);
                pass.draw(0..4, batch.range.clone());
                return Ok(());
            }
            Source::Layer(page_id) => {
                let (_, records) = self
                    .layer_records
                    .as_ref()
                    .ok_or_else(|| RenderError::Graphics("layer records are missing".into()))?;
                state.set_pipeline(pass, ActivePipeline::Layer, &pipelines.layers.pipeline);
                pass.set_bind_group(0, records, &[]);
                pass.set_bind_group(1, self.layer_atlas.page_binding(page_id)?, &[]);
                state.gradient_offset = None;
                pass.draw(0..4, batch.range.clone());
                return Ok(());
            }
            Source::Stroke(page) => {
                state.set_pipeline(pass, ActivePipeline::Stroke, &pipelines.strokes.composite);
                pass.set_bind_group(0, self.atlas.page(page as usize)?, &[]);
            }
            Source::GradientStroke(page) => {
                state.set_pipeline(
                    pass,
                    ActivePipeline::GradientStroke,
                    &pipelines.strokes.gradient_composite,
                );
                pass.set_bind_group(0, self.atlas.page(page as usize)?, &[]);
                state.set_gradients(pass, self.gradients.binding()?, gradient_offset);
            }
            Source::Fill => {
                state.set_pipeline(pass, ActivePipeline::Fill, &pipelines.fill);
            }
            Source::Mask(index) => {
                state.set_pipeline(pass, ActivePipeline::Mask, &pipelines.masks.pipeline);
                pass.set_bind_group(0, pipelines.masks.bind(index, 0)?, &[]);
            }
            Source::GradientMask(index) => {
                let pipeline = pipelines.masks.gradient_pipeline.as_ref().ok_or_else(|| {
                    RenderError::Graphics("missing gradient mask pipeline".into())
                })?;
                state.set_pipeline(pass, ActivePipeline::GradientMask, pipeline);
                pass.set_bind_group(0, pipelines.masks.bind(index, 0)?, &[]);
                state.set_gradients(pass, self.gradients.binding()?, gradient_offset);
            }
            Source::SquaredMask(index) | Source::GradientSquaredMask(index) => {
                let (kind, pipeline, has_grad) =
                    if matches!(batch.source, Source::GradientSquaredMask(_)) {
                        (
                            ActivePipeline::GradientSquaredMask,
                            &pipelines.masks.gradient_squared_pipeline,
                            true,
                        )
                    } else {
                        (
                            ActivePipeline::SquaredMask,
                            &pipelines.masks.squared_pipeline,
                            false,
                        )
                    };
                let pipeline = pipeline
                    .as_ref()
                    .ok_or_else(|| RenderError::Graphics("missing squared mask pipeline".into()))?;
                state.set_pipeline(pass, kind, pipeline);
                pass.set_bind_group(0, pipelines.masks.bind(index, 0)?, &[]);
                if has_grad {
                    state.set_gradients(pass, self.gradients.binding()?, gradient_offset);
                }
            }
            Source::TextMask(index) => {
                let pipeline =
                    pipelines.masks.text_pipeline.as_ref().ok_or_else(|| {
                        RenderError::Graphics("missing text mask pipeline".into())
                    })?;
                state.set_pipeline(pass, ActivePipeline::TextMask, pipeline);
                pass.set_bind_group(0, pipelines.masks.bind(index, 0)?, &[]);
            }
            Source::GradientTextMask(index) => {
                let pipeline =
                    pipelines
                        .masks
                        .gradient_text_pipeline
                        .as_ref()
                        .ok_or_else(|| {
                            RenderError::Graphics("missing gradient text mask pipeline".into())
                        })?;
                state.set_pipeline(pass, ActivePipeline::GradientTextMask, pipeline);
                pass.set_bind_group(0, pipelines.masks.bind(index, 0)?, &[]);
                state.set_gradients(pass, self.gradients.binding()?, gradient_offset);
            }
            Source::Image { index, filter } => {
                state.set_pipeline(pass, ActivePipeline::Image, &pipelines.images.pipeline);
                pass.set_bind_group(0, pipelines.images.bind(index, filter)?, &[]);
            }
        }
        pass.draw(batch.range.clone(), 0..1);
        Ok(())
    }

    /// Renders ordered primitives and queues presentation of one nonzero surface.
    ///
    /// `before_present` lets a native host notify its compositor immediately before
    /// presentation. The host decides when work is necessary and handles
    /// recovery/occlusion from [`Frame`]; see the host integration example on
    /// [`Renderer`]. While the renderer has no nonzero extent this returns
    /// [`Frame::Occluded`] without acquiring a frame or preparing `scene`.
    /// This adapter clips to the logical viewport and composites straight-alpha
    /// inputs into a premultiplied or opaque destination in linear light.
    ///
    /// # Errors
    /// - [`RenderError::Limit`] when the scene exceeds a
    ///   [`ResourceKind::scene_budget_bytes`], a resource exceeds the device texture
    ///   dimension, its vertices exceed the device buffer or a `u32` draw range,
    ///   its shape, gradient or stroke records exceed the device's storage buffer
    ///   binding size ([`LimitError::ShapeRecords`], [`LimitError::GradientRecords`],
    ///   [`LimitError::StrokeRecords`]), or the coverage pages of its strokes
    ///   exceed [`Renderer::STROKE_COVERAGE_BUDGET`]
    ///   ([`LimitError::StrokeCoverage`]).
    /// - [`RenderError::Shape`] when a shape cannot be prepared for the frame:
    ///   its geometry lies beyond the range that can be evaluated, or it is
    ///   malformed.
    /// - [`RenderError::Drawing`] when the vector fallback cannot flatten or
    ///   rasterize a path, or a gradient or stroke cannot be prepared: beyond the evaluation range or over its tile budgets.
    /// - [`RenderError::UnsupportedGraphics`] for a drawing command or sampling
    ///   mode, added by a newer runtime, that this adapter does not know.
    /// - [`RenderError::Graphics`] when the scene breaks an internal invariant,
    ///   such as a dangling resource reference.
    ///
    /// A failed preparation presents nothing; the next call prepares from scratch.
    /// Acquisition validation and other GPU errors arrive through the
    /// notification callback supplied to [`new`](Self::new).
    pub fn render(
        &mut self,
        scene: DisplayList,
        before_present: impl FnOnce(),
    ) -> Result<Frame, RenderError> {
        if self.extent.is_none() {
            return Ok(Frame::Occluded);
        }
        self.prepare_scene(scene)?;
        let texture = self.surface.get_current_texture();
        if matches!(texture, wgpu::CurrentSurfaceTexture::Outdated) {
            self.surface.configure(&self.device, &self.config);
        }
        let (frame, suboptimal) = match acquired(texture) {
            Ok(frame) => frame,
            Err(outcome) => return Ok(outcome),
        };
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(self.render_format),
            ..Default::default()
        });
        let encoder = self.encode(&view, self.presentation_destination())?;
        self.queue.submit([encoder.finish()]);
        self.atlas.mark_drawn(&self.encoded.strokes);
        before_present();
        self.queue.present(frame);
        if suboptimal {
            self.surface.configure(&self.device, &self.config);
        }
        Ok(Frame::Presented)
    }
    /// Renders `scene` into an offscreen texture of the configured
    /// [`extent`](Self::extent) and reads the pixels back as an owned 8-bit sRGB
    /// RGBA frame with linear-premultiplied color encoded as sRGB. Background
    /// alpha is preserved even when native presentation uses an opaque surface.
    ///
    /// This is how the default host answers a capture request: the same
    /// prepared scene the surface shows, rendered once more to a texture that
    /// is never presented, so a capture does not depend on the compositor and
    /// does not disturb presentation. After the scene is prepared, the
    /// read-back blocks the calling thread for at most
    /// [`Renderer::READBACK_TIMEOUT`] in total; call it from the UI thread
    /// between frames, never from a time-critical producer callback.
    ///
    /// # Errors
    /// - [`RenderError::Unconfigured`] while the renderer has no nonzero extent.
    /// - [`RenderError::Limit`] when the capture exceeds the frame image size,
    ///   and for the scene limits of [`render`](Self::render). The extent
    ///   itself was checked against the device texture dimension by
    ///   [`resize`](Self::resize).
    /// - [`RenderError::Shape`], [`RenderError::Drawing`] and
    ///   [`RenderError::UnsupportedGraphics`] as for `render`;
    ///   `UnsupportedGraphics` also for a surface format that is not 8-bit sRGB.
    /// - [`RenderError::Graphics`] for read-back failures and timeouts.
    pub fn render_offscreen(
        &mut self,
        scene: DisplayList,
    ) -> Result<pert_ui_scene::FrameImage, RenderError> {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = scene;
            Err(RenderError::UnsupportedGraphics(
                "synchronous offscreen GPU read-back is not supported on WebGPU".into(),
            ))
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let extent = self.extent.ok_or(RenderError::Unconfigured)?;
            let (width, height) = (extent.width(), extent.height());
            let swap = match self.config.format {
                wgpu::TextureFormat::Bgra8UnormSrgb => true,
                wgpu::TextureFormat::Rgba8UnormSrgb => false,
                other => {
                    return Err(RenderError::UnsupportedGraphics(format!(
                        "capture needs an 8-bit sRGB surface, found {other:?}"
                    )));
                }
            };
            // Refuse before allocating anything the limit forbids.
            let bytes = u64::from(width)
                .checked_mul(u64::from(height))
                .and_then(|pixels| pixels.checked_mul(4));
            if bytes.is_none_or(|bytes| bytes > pert_ui_scene::FrameImage::MAX_BYTES as u64) {
                return Err(LimitError::FrameSize { width, height }.into());
            }
            // `resize` checked the extent against this device's texture dimension
            // before configuring it, so it is not checked again here.
            self.prepare_scene(scene)?;
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("pert-ui capture"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.config.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            // Rows are padded to the copy alignment unless the device copies
            // unpadded rows, and unpadded after mapping.
            let padded = readback_row_bytes(
                width,
                self.device
                    .features()
                    .contains(wgpu::Features::UNRESTRICTED_BYTES_PER_ROW),
            );
            let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("pert-ui capture read-back"),
                size: (padded * height as usize) as u64,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            let view = texture.create_view(&Default::default());
            let mut encoder = self.encode(&view, Destination::Premultiplied)?;
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &buffer,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(padded as u32),
                        rows_per_image: Some(height),
                    },
                },
                wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
            self.queue.submit([encoder.finish()]);
            self.atlas.mark_drawn(&self.encoded.strokes);
            // The deadline bounds the wait for the GPU, not the preparation above.
            let deadline = std::time::Instant::now() + Self::READBACK_TIMEOUT;
            let (send, receive) = std::sync::mpsc::sync_channel(1);
            buffer
                .slice(..)
                .map_async(wgpu::MapMode::Read, move |result| {
                    let _ = send.send(result);
                });
            // One deadline bounds both the GPU wait and the mapping callback.
            let remaining = || deadline.saturating_duration_since(std::time::Instant::now());
            self.device
                .poll(wgpu::PollType::Wait {
                    submission_index: None,
                    timeout: Some(remaining()),
                })
                .map_err(|e| RenderError::Graphics(format!("capture read-back: {e}")))?;
            receive
                .recv_timeout(remaining())
                .map_err(|e| RenderError::Graphics(format!("capture read-back: {e}")))?
                .map_err(|e| RenderError::Graphics(e.to_string()))?;
            let mapped = buffer
                .slice(..)
                .get_mapped_range()
                .map_err(|e| RenderError::Graphics(e.to_string()))?;
            let rgba = unpack_readback(&mapped, width, height, padded, swap);
            drop(mapped);
            buffer.unmap();
            pert_ui_scene::FrameImage::new(width, height, rgba)
                .map_err(|e| RenderError::Graphics(e.to_string()))
        }
    }
    fn prepare_scene(&mut self, scene: DisplayList) -> Result<(), RenderError> {
        let scene = self.rasterizer.prepare_fills(&scene)?;
        self.prepare_rasterized(scene)
    }
    // Encodes and uploads a scene whose vectors are coverage masks, except
    // the strokes this renderer covers itself.
    fn prepare_rasterized(&mut self, scene: DisplayList) -> Result<(), RenderError> {
        let mapping = self.extent.and_then(|extent| frame_mapping(&scene, extent));
        if !prepared_for(self.scene.as_ref(), self.mapping, &scene, mapping) {
            // Every failed preparation must force a full rebuild on the next call.
            let update_gradients = self.mapping != mapping
                || self
                    .scene
                    .as_ref()
                    .is_none_or(|old| old.gradients() != scene.gradients());
            self.scene = None;
            let limits = self.device.limits();
            let record_budget = limits
                .max_storage_buffer_binding_size
                .min(limits.max_buffer_size);
            let layer_plan =
                layers::plan(&scene, mapping.as_ref(), limits.max_texture_dimension_2d)?;
            if update_gradients {
                self.gradients.prepare(
                    (&self.device, &self.queue),
                    &self.pipelines.shapes.gradient_layout,
                    scene.gradients(),
                    mapping.as_ref(),
                    &layer_plan.gradient_shifts,
                    record_budget,
                )?;
            } else if !scene.gradients().is_empty()
                && self.gradients.shifts_changed(&layer_plan.gradient_shifts)
            {
                self.gradients.update_shifts(
                    (&self.device, &self.queue),
                    &self.pipelines.shapes.gradient_layout,
                    &layer_plan.gradient_shifts,
                );
            }
            let encoded =
                self.encoded
                    .prepare_with_layers(&scene, mapping, &layer_plan, record_budget)?;
            let bytes = &encoded.bytes;
            let max = self.device.limits().max_buffer_size;
            if bytes.len() as u64 > max {
                return Err(LimitError::VertexBuffer {
                    bytes: bytes.len() as u64,
                    max,
                }
                .into());
            }
            self.pipelines
                .masks
                .prepare(&self.device, &self.queue, scene.masks())?;
            self.pipelines
                .images
                .prepare(&self.device, &self.queue, scene.images())?;
            // Nothing after this point fails, so the GPU buffers and
            // `self.encoded`, which the next upload is compared with, change
            // together.
            upload_retained_buffer(
                &self.device,
                &self.queue,
                &mut self.vertices,
                "pert-ui retained vertices",
                wgpu::BufferUsages::VERTEX,
                &self.encoded.bytes,
                bytes,
                max,
            );
            upload_storage_binding(
                &self.device,
                &self.queue,
                &mut self.records,
                "pert-ui shape records",
                &self.encoded.records,
                &encoded.records,
                record_budget,
                |device, buffer| self.pipelines.shapes.bind(device, buffer),
            );
            upload_storage_binding(
                &self.device,
                &self.queue,
                &mut self.shadow_records,
                "pert-ui shadow records",
                &self.encoded.shadow_records,
                &encoded.shadow_records,
                record_budget,
                |device, buffer| self.pipelines.shadows.bind(device, buffer),
            );
            upload_storage_binding(
                &self.device,
                &self.queue,
                &mut self.layer_records,
                "pert-ui layer records",
                &self.encoded.layer_records,
                &encoded.layer_records,
                record_budget,
                |device, buffer| self.pipelines.layers.bind_records(device, buffer),
            );
            self.layer_atlas.prepare(
                &self.device,
                &self.pipelines.layers,
                &layer_plan.pages,
                self.render_format,
            );
            self.atlas.upload(
                &self.device,
                &self.queue,
                &self.pipelines.strokes,
                &self.encoded.strokes,
                &encoded.strokes,
                record_budget,
            );
            self.encoded = encoded;
            self.scene = Some(scene);
            self.mapping = mapping;
        }
        Ok(())
    }
}

/// Uploads the changed part of a storage record buffer, growing it
/// geometrically and rebuilding its bind group whenever replaced.
#[allow(clippy::too_many_arguments)]
fn upload_storage_binding(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    slot: &mut Option<(wgpu::Buffer, wgpu::BindGroup)>,
    label: &str,
    before: &[u8],
    after: &[u8],
    budget: u64,
    bind: impl FnOnce(&wgpu::Device, &wgpu::Buffer) -> wgpu::BindGroup,
) {
    if after.is_empty() {
        return;
    }
    let (mut buf, binding) = match slot.take() {
        Some((buf, binding)) => (Some(buf), Some(binding)),
        None => (None, None),
    };
    let (replaced, _) = upload_retained_buffer(
        device,
        queue,
        &mut buf,
        label,
        wgpu::BufferUsages::STORAGE,
        before,
        after,
        budget,
    );
    if let Some(buf) = buf {
        let binding = match binding {
            Some(bg) if !replaced => bg,
            _ => bind(device, &buf),
        };
        *slot = Some((buf, binding));
    }
}

// Whether the scene prepared last, for the frame mapping it was prepared
// for, is still what `scene` needs under `mapping`. Shape records are in
// frame pixels, so an equal scene is prepared again for another extent.
fn prepared_for(
    current: Option<&DisplayList>,
    current_mapping: Option<pert_ui_scene::FrameMapping>,
    scene: &DisplayList,
    mapping: Option<pert_ui_scene::FrameMapping>,
) -> bool {
    current == Some(scene) && current_mapping == mapping
}

// How `scene`'s logical coordinates map onto a frame of `extent`; `None`
// when either has no extent, where nothing is drawn.
fn frame_mapping(
    scene: &DisplayList,
    extent: PhysicalExtent,
) -> Option<pert_ui_scene::FrameMapping> {
    pert_ui_scene::FrameMapping::new(extent.width(), extent.height(), scene.viewport()).ok()
}

#[cfg(test)]
fn geometry(scene: &DisplayList) -> Result<(Vec<u8>, Vec<Batch>), RenderError> {
    let (mut bytes, mut batches) = (Vec::new(), Vec::new());
    let mapping = frame_mapping(scene, scene.viewport().frame_extent());
    geometry_commands(
        scene,
        scene.commands(),
        mapping.as_ref(),
        layers::TargetPlacement::root(mapping.as_ref()),
        &mut bytes,
        &mut Vec::new(),
        &mut Vec::new(),
        &mut batches,
        &mut None,
    )?;
    Ok((bytes, batches))
}
// Appends one quad, two triangles of 32-byte vertices.
/// Vertex attributes for 32-byte gradient quads carrying a flat `u32` gradient
/// index at byte offset 8 and `uv`/offset at byte offset 24.
const GRADIENT_QUAD_ATTRIBUTES: [wgpu::VertexAttribute; 3] = [
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x2,
        offset: 0,
        shader_location: 0,
    },
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Uint32,
        offset: 8,
        shader_location: 1,
    },
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x2,
        offset: 24,
        shader_location: 2,
    },
];

fn push_quad(bytes: &mut Vec<u8>, vertices: [[f32; 8]; 6]) {
    let mut quad = [0; 6 * 32];
    let values = quad.as_chunks_mut::<4>().0.iter_mut();
    for (bytes, value) in values.zip(vertices.as_flattened()) {
        *bytes = value.to_ne_bytes();
    }
    bytes.extend_from_slice(&quad);
}

fn push_gradient_quad(bytes: &mut Vec<u8>, gradient_index: u32, vertices: [[f32; 4]; 6]) {
    let mut quad = [0u8; 6 * 32];
    let index = gradient_index.to_ne_bytes();
    for (slot, [x, y, u, v]) in quad.as_chunks_mut::<32>().0.iter_mut().zip(vertices) {
        slot[0..4].copy_from_slice(&x.to_ne_bytes());
        slot[4..8].copy_from_slice(&y.to_ne_bytes());
        slot[8..12].copy_from_slice(&index);
        slot[24..28].copy_from_slice(&u.to_ne_bytes());
        slot[28..32].copy_from_slice(&v.to_ne_bytes());
    }
    bytes.extend_from_slice(&quad);
}
// Encodes `commands`: vertices appended to `bytes` for quads, and records
// appended to `records` for each shape, whose batch is a range of record
// indices counted from `records`' start, as any other batch's is of vertices
// from `bytes`' start. A stroke is prepared into `stroke`, which holds the
// last one: it has neither vertices nor a batch until the frame places it.
fn validate_command_gradients(
    scene: &DisplayList,
    command: &DrawCommand,
) -> Result<(), RenderError> {
    let check = |paint: pert_ui_scene::RecordedPaint| -> Result<(), RenderError> {
        if let pert_ui_scene::Paint::Gradient(id) = paint
            && scene.gradient(id).is_none()
        {
            return Err(RenderError::Graphics(
                "invalid scene gradient reference".into(),
            ));
        }
        Ok(())
    };
    match command {
        DrawCommand::DrawShape { fill, border, .. } => {
            if let Some(paint) = fill {
                check(*paint)?;
            }
            if let Some(border) = border {
                check(border.paint())?;
            }
        }
        DrawCommand::DrawMask { paint, .. } | DrawCommand::DrawVector { paint, .. } => {
            check(*paint)?;
        }
        _ => {}
    }
    Ok(())
}

fn push_solid_box(
    solid_box: shapes::SolidBox,
    bytes: &mut Vec<u8>,
    batches: &mut Vec<Batch>,
) -> Result<(), LimitError> {
    let [l, t, r, b] = solid_box.ndc;
    let [red, green, blue, alpha] = solid_box.straight();
    let start = u32::try_from(bytes.len() / 32).map_err(|_| LimitError::VertexCount)?;
    let end = start.checked_add(6).ok_or(LimitError::VertexCount)?;
    push_quad(
        bytes,
        [[l, t], [l, b], [r, t], [r, t], [l, b], [r, b]]
            .map(|[x, y]| [x, y, red, green, blue, alpha, 0.0, 0.0]),
    );
    push_batch(
        batches,
        Batch {
            range: start..end,
            source: Source::Fill,
        },
    );
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn geometry_commands(
    scene: &DisplayList,
    commands: &[DrawCommand],
    mapping: Option<&pert_ui_scene::FrameMapping>,
    target: layers::TargetPlacement,
    bytes: &mut Vec<u8>,
    records: &mut Vec<u8>,
    shadow_records: &mut Vec<u8>,
    batches: &mut Vec<Batch>,
    stroke: &mut Option<strokes::Encoded>,
) -> Result<(), RenderError> {
    let width = f64::from(scene.viewport().width());
    let height = f64::from(scene.viewport().height());
    if width == 0.0 || height == 0.0 {
        return Ok(());
    }
    let frame_size = mapping.map(|m| [m.frame_width(), m.frame_height()]);
    for command in commands {
        validate_command_gradients(scene, command)?;
        if let DrawCommand::DrawShape {
            geometry,
            fill,
            border,
            clip,
            ..
        } = command
        {
            // Without a frame mapping the frame has no extent to draw into.
            let start = u32::try_from(records.len() / shapes::RECORD_BYTES)
                .map_err(|_| LimitError::VertexCount)?;
            let (count, solid_box) = match mapping {
                Some(mapping) => {
                    shapes::append(geometry, *fill, *border, *clip, mapping, target, records)?
                }
                None => (0, None),
            };
            let source = if matches!(fill, Some(pert_ui_scene::Paint::Gradient(_)))
                || matches!(
                    border.map(|b| b.paint()),
                    Some(pert_ui_scene::Paint::Gradient(_))
                ) {
                Source::GradientShape
            } else {
                Source::Shape
            };
            if count > 0 {
                let end = start.checked_add(count).ok_or(LimitError::VertexCount)?;
                push_batch(
                    batches,
                    Batch {
                        range: start..end,
                        source,
                    },
                );
            }
            // A rectangle's solid box, one color, through the fill pipeline:
            // after its strips, which it does not overlap.
            if let Some(solid_box) = solid_box {
                push_solid_box(solid_box, bytes, batches)?;
            }
            continue;
        }
        if let DrawCommand::DrawShadow {
            caster,
            shadow,
            color,
            clip,
            ..
        } = *command
        {
            // Lowering turned every coverage shadow into masks.
            let (rect, shape, inner) = match caster {
                pert_ui_scene::ShadowCaster::Shape { rect, shape, .. } => (rect, shape, false),
                pert_ui_scene::ShadowCaster::InnerShape { rect, shape, .. } => (rect, shape, true),
                _ => {
                    return Err(RenderError::UnsupportedGraphics(
                        "unlowered coverage shadow".into(),
                    ));
                }
            };
            let start = u32::try_from(shadow_records.len() / shadows::RECORD_BYTES)
                .map_err(|_| LimitError::VertexCount)?;
            let (count, solid_box) = match mapping {
                Some(mapping) => shadows::append(
                    (rect, shape, shadow, inner),
                    color,
                    clip,
                    mapping,
                    target,
                    shadow_records,
                )?,
                None => (0, None),
            };
            if count > 0 {
                let end = start.checked_add(count).ok_or(LimitError::VertexCount)?;
                push_batch(
                    batches,
                    Batch {
                        range: start..end,
                        source: Source::Shadow,
                    },
                );
            }
            if let Some(solid_box) = solid_box {
                push_solid_box(solid_box, bytes, batches)?;
            }
            continue;
        }
        if let DrawCommand::DrawVector {
            vector,
            origin,
            scale,
            paint,
            clip,
        } = *command
        {
            let vector = scene
                .vector(vector)
                .ok_or_else(|| RenderError::Graphics("invalid scene vector reference".into()))?;
            // Without a frame mapping the frame has no extent to draw into.
            if let Some(mapping) = mapping {
                *stroke = strokes::encode(vector, origin, scale, paint, clip, mapping)?;
            }
            continue;
        }
        let (rect, paint, clip, source, turn) = match *command {
            DrawCommand::FillRect { rect, color } => (
                rect,
                pert_ui_scene::Paint::Solid(color),
                None,
                Source::Fill,
                QuarterTurn::None,
            ),
            DrawCommand::DrawMask {
                rect,
                paint,
                clip,
                mask,
                turn,
                blend,
            } => {
                scene
                    .mask(mask)
                    .ok_or_else(|| RenderError::Graphics("invalid scene mask reference".into()))?;
                let source = match (blend, paint) {
                    (MaskBlend::Linear, pert_ui_scene::Paint::Solid(_)) => {
                        Source::Mask(mask.index())
                    }
                    (MaskBlend::Linear, pert_ui_scene::Paint::Gradient(_)) => {
                        Source::GradientMask(mask.index())
                    }
                    (MaskBlend::Text, pert_ui_scene::Paint::Solid(_)) => {
                        Source::TextMask(mask.index())
                    }
                    (MaskBlend::Text, pert_ui_scene::Paint::Gradient(_)) => {
                        Source::GradientTextMask(mask.index())
                    }
                    (MaskBlend::Squared, pert_ui_scene::Paint::Solid(_)) => {
                        Source::SquaredMask(mask.index())
                    }
                    (MaskBlend::Squared, pert_ui_scene::Paint::Gradient(_)) => {
                        Source::GradientSquaredMask(mask.index())
                    }
                    (MaskBlend::Linear | MaskBlend::Text | MaskBlend::Squared, _) => {
                        return Err(RenderError::UnsupportedGraphics(
                            "unknown mask paint".into(),
                        ));
                    }
                    _ => {
                        return Err(RenderError::UnsupportedGraphics(
                            "unknown mask blend mode".into(),
                        ));
                    }
                };
                (rect, paint, clip, source, turn)
            }
            DrawCommand::DrawImage {
                rect,
                image,
                tint,
                sampling,
                clip,
                turn,
            } => {
                scene
                    .image(image)
                    .ok_or_else(|| RenderError::Graphics("invalid scene image reference".into()))?;
                // Index into the image cache's filters, in `textures::IMAGES` order.
                let filter = match sampling {
                    ImageSampling::Linear => 0,
                    ImageSampling::Nearest => 1,
                    _ => {
                        return Err(RenderError::UnsupportedGraphics(
                            "unknown image sampling mode".into(),
                        ));
                    }
                };
                let source = Source::Image {
                    index: image.index(),
                    filter,
                };
                (rect, pert_ui_scene::Paint::Solid(tint), clip, source, turn)
            }
            _ => {
                return Err(RenderError::UnsupportedGraphics(
                    "unknown drawing command".into(),
                ));
            }
        };
        let [x, y, w, h] = rect.values().map(f64::from);
        let [cx, cy, cw, ch] = clip.map_or([0.0, 0.0, width, height], |clip| {
            clip.values().map(f64::from)
        });
        let left = x.max(0.0).max(cx);
        let right = (x + w).min(width).min(cx + cw);
        let top = y.max(0.0).max(cy);
        let bottom = (y + h).min(height).min(cy + ch);
        if right <= left
            || bottom <= top
            || matches!(paint, pert_ui_scene::Paint::Solid(color) if color.alpha() == 0.0)
        {
            continue;
        }
        let [l, t, r, b] =
            target.ndc_logical([left, top, right, bottom], [width, height], frame_size);
        let u0 = ((left - x) / w) as f32;
        let u1 = ((right - x) / w) as f32;
        let v0 = ((top - y) / h) as f32;
        let v1 = ((bottom - y) / h) as f32;
        let start = u32::try_from(bytes.len() / 32).map_err(|_| LimitError::VertexCount)?;
        let end = start.checked_add(6).ok_or(LimitError::VertexCount)?;
        // `u`/`v` are fractions of the destination; a quarter turn maps them to
        // the upright source, so a clip crops the turned picture consistently.
        let corners = [
            [l, t, u0, v0],
            [l, b, u0, v1],
            [r, t, u1, v0],
            [r, t, u1, v0],
            [l, b, u0, v1],
            [r, b, u1, v1],
        ];
        match paint {
            pert_ui_scene::Paint::Solid(color) => {
                let [red, green, blue, alpha] = color.channels();
                push_quad(
                    bytes,
                    corners.map(|[x, y, u, v]| {
                        let [u, v] = turn.source(u, v);
                        [x, y, red, green, blue, alpha, u, v]
                    }),
                );
            }
            pert_ui_scene::Paint::Gradient(id) => {
                let index = u32::try_from(id.index()).map_err(|_| LimitError::VertexCount)?;
                push_gradient_quad(
                    bytes,
                    index,
                    corners.map(|[x, y, u, v]| {
                        let [u, v] = turn.source(u, v);
                        [x, y, u, v]
                    }),
                );
            }
            _ => {
                return Err(RenderError::UnsupportedGraphics("unknown paint".into()));
            }
        }
        push_batch(
            batches,
            Batch {
                range: start..end,
                source,
            },
        );
    }
    Ok(())
}
#[cfg(test)]
fn vertices(scene: &DisplayList) -> Result<Vec<u8>, RenderError> {
    Ok(geometry(&scene.rasterized()?)?.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pert_ui_runtime::Element;

    #[test]
    fn coverage_shadows_are_refused_until_lowered() -> Result<(), Box<dyn std::error::Error>> {
        use pert_ui_runtime::{
            Color, Component, DrawError, Length, MaskImage, Painter, Rect, RuntimeError, Shadow,
            UpdateContext, Viewport,
        };
        struct Glow;
        impl Component for Glow {
            fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
                Ok(())
            }
            fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
                let mask = MaskImage::new(2, 2, vec![255; 4])?;
                let glow = Shadow::new(Length::new(4.0)?);
                painter.shadow_mask(&mask, Rect::new(10.0, 10.0, 8.0, 8.0)?, glow, Color::WHITE);
                Ok(())
            }
        }
        let mut ui = crate::noto_runtime();
        ui.mount_tree(Element::new("glow", Glow))?;
        ui.set_viewport(Viewport::new(40.0, 40.0, 1.0)?)?;
        ui.flush(std::time::Duration::ZERO)?;
        let scene = ui.paint()?;
        assert!(matches!(
            geometry(&scene),
            Err(RenderError::UnsupportedGraphics(_))
        ));
        let lowered = pert_ui_runtime::VectorRasterizer::default().prepare_fills(&scene)?;
        assert!(geometry(&lowered).is_ok());
        Ok(())
    }

    #[test]
    fn a_shape_that_cannot_be_prepared_keeps_its_typed_cause() {
        use pert_ui_runtime::ShapePrepareError;
        for cause in [
            ShapePrepareError::OutOfRange,
            ShapePrepareError::BorderNotAllowed,
        ] {
            let error = RenderError::from(cause);
            assert!(matches!(error, RenderError::Shape(kept) if kept == cause));
            assert_eq!(error.to_string(), cause.to_string());
        }
    }

    #[test]
    fn capture_rows_are_padded_only_without_unrestricted_copies() {
        // 37 pixels are 148 bytes: the pixels alone, or one 256-byte row.
        assert_eq!(readback_row_bytes(37, true), 148);
        assert_eq!(readback_row_bytes(37, false), 256);
        // A row that already fills the alignment is never padded.
        assert_eq!(readback_row_bytes(64, false), 256);
        assert_eq!(readback_row_bytes(65, false), 512);
        assert_eq!(readback_row_bytes(65, true), 260);
    }

    #[test]
    fn capture_read_back_unpacks_padded_and_swapped_rows() {
        let (width, height) = (37_u32, 3_u32);
        // Pixel (x, y) is RGBA [x, y, x + y, 255 - x] in the expected frame.
        let pixel = |x: u32, y: u32| [x as u8, y as u8, (x + y) as u8, 255 - x as u8];
        let expected: Vec<u8> = (0..height)
            .flat_map(|y| (0..width).flat_map(move |x| pixel(x, y)))
            .collect();
        for unrestricted in [true, false] {
            for swap in [false, true] {
                let row_bytes = readback_row_bytes(width, unrestricted);
                // The device's buffer, with its padding filled with a marker.
                let mut mapped = vec![0xAB; row_bytes * height as usize];
                for y in 0..height {
                    for x in 0..width {
                        let [r, g, b, a] = pixel(x, y);
                        let at = y as usize * row_bytes + x as usize * 4;
                        let stored = if swap { [b, g, r, a] } else { [r, g, b, a] };
                        mapped[at..at + 4].copy_from_slice(&stored);
                    }
                }
                assert_eq!(
                    unpack_readback(&mapped, width, height, row_bytes, swap),
                    expected,
                    "unrestricted {unrestricted}, swap {swap}"
                );
            }
        }
    }

    #[test]
    fn renderer_implements_debug() {
        fn debug<T: std::fmt::Debug>() {}
        debug::<Renderer>();
    }

    #[test]
    fn surface_alpha_prefers_opaque_and_rejects_undefined_policies() {
        use wgpu::CompositeAlphaMode::{Auto, Inherit, Opaque, PostMultiplied, PreMultiplied};
        assert_eq!(surface_alpha(&[PreMultiplied, Opaque]), Ok(Opaque));
        assert_eq!(surface_alpha(&[Auto, PreMultiplied]), Ok(PreMultiplied));
        for modes in [&[][..], &[Auto][..], &[Inherit][..], &[PostMultiplied][..]] {
            assert!(matches!(
                surface_alpha(modes),
                Err(RenderError::UnsupportedGraphics(_))
            ));
        }
    }

    #[test]
    fn destination_clear_respects_compositor_alpha_and_capture_color() {
        let color = Color::from_linear(0.25, 0.5, 1.0, 0.5).expect("valid color");
        assert_eq!(
            Destination::Opaque.clear(color),
            wgpu::Color {
                r: 0.25,
                g: 0.5,
                b: 1.0,
                a: 1.0
            }
        );
        assert_eq!(
            Destination::Premultiplied.clear(color),
            wgpu::Color {
                r: 0.125,
                g: 0.25,
                b: 0.5,
                a: 0.5
            }
        );
        assert_eq!(
            Destination::Premultiplied
                .clear(Color::from_linear(1.0, 1.0, 1.0, 0.0).expect("valid color")),
            wgpu::Color::TRANSPARENT
        );
    }
    use pert_ui_runtime::{
        Component, DrawError, Painter, Rect, RuntimeError, UpdateContext, Viewport,
    };

    #[test]
    #[ignore = "requires a native desktop session and hardware GPU adapter"]
    fn native_gpu_pixel_readback() -> Result<(), Box<dyn std::error::Error>> {
        native_smoke::pixel_readback()
    }

    #[test]
    #[ignore = "requires a native desktop session and hardware GPU adapter"]
    fn native_damage_area_probe() -> Result<(), Box<dyn std::error::Error>> {
        native_smoke::damage_area_probe()
    }

    #[test]
    #[ignore = "requires a native desktop session and hardware GPU adapter"]
    fn native_pass_timing_probe() -> Result<(), Box<dyn std::error::Error>> {
        pass_timing_probe::pass_timing_probe()
    }

    #[test]
    #[ignore = "requires a native desktop session and hardware GPU adapter"]
    fn native_realtime_workload_probe() -> Result<(), Box<dyn std::error::Error>> {
        realtime_probe::realtime_workload_probe()
    }

    #[test]
    #[ignore = "requires a native desktop session and hardware GPU adapter"]
    fn native_cpu_gpu_parity() -> Result<(), Box<dyn std::error::Error>> {
        cpu_parity::cpu_gpu_parity()
    }

    #[test]
    #[ignore = "requires a native desktop session and hardware GPU adapter"]
    fn native_text_rendering_probe() -> Result<(), Box<dyn std::error::Error>> {
        cpu_parity::text_rendering_probe()
    }

    #[test]
    #[ignore = "requires a native desktop session and hardware GPU adapter"]
    fn native_zero_size_surface_is_unconfigured() -> Result<(), Box<dyn std::error::Error>> {
        native_smoke::zero_size()
    }

    #[test]
    fn a_quarter_turn_permutes_the_source_and_a_clip_crops_it_consistently()
    -> Result<(), Box<dyn std::error::Error>> {
        use pert_ui_runtime::QuarterTurn;
        struct Turned;
        impl Component for Turned {
            fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
                Ok(())
            }
            fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
                let mask = MaskImage::new(2, 1, vec![255, 0])?;
                let tall = Rect::new(0.0, 0.0, 50.0, 100.0)?;
                painter.draw_mask_turned(&mask, tall, Color::WHITE, QuarterTurn::Right);
                // The lower half of the same turned picture.
                painter.with_clip(Rect::new(50.0, 50.0, 50.0, 50.0)?, |painter| {
                    let beside = Rect::new(50.0, 0.0, 50.0, 100.0).expect("valid");
                    painter.draw_mask_turned(&mask, beside, Color::WHITE, QuarterTurn::Right);
                });
                Ok(())
            }
        }
        let mut ui = crate::noto_runtime();
        ui.mount_tree(Element::new("turned", Turned))?;
        ui.set_viewport(Viewport::new(100.0, 100.0, 1.0)?)?;
        ui.flush(std::time::Duration::ZERO)?;
        let (bytes, _) = geometry(&ui.paint()?)?;
        let vertices = bytes.as_chunks::<32>().0;
        let uv = |vertex: &[u8; 32]| -> Result<[f32; 2], std::array::TryFromSliceError> {
            Ok([
                f32::from_ne_bytes(vertex[24..28].try_into()?),
                f32::from_ne_bytes(vertex[28..32].try_into()?),
            ])
        };
        // Vertex order is top-left, bottom-left, top-right, ... Turned clockwise,
        // the destination's top-left shows the source's bottom-left, and going
        // down the destination walks the source from left to right.
        assert_eq!(uv(&vertices[0])?, [0.0, 1.0]);
        assert_eq!(uv(&vertices[1])?, [1.0, 1.0]);
        assert_eq!(uv(&vertices[2])?, [0.0, 0.0]);
        // Cropped to its lower half, the quad starts halfway along the source.
        assert_eq!(uv(&vertices[6])?, [0.5, 1.0]);
        assert_eq!(uv(&vertices[7])?, [1.0, 1.0]);
        Ok(())
    }

    #[test]
    fn images_batch_by_resource_and_filter_and_crop_their_source()
    -> Result<(), Box<dyn std::error::Error>> {
        use pert_ui_runtime::{ImageSampling, RasterImage};
        struct Images(RasterImage, RasterImage);
        impl Component for Images {
            fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
                Ok(())
            }
            fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
                let full = Rect::new(0.0, 0.0, 100.0, 100.0)?;
                painter.draw_image(&self.0, full, ImageSampling::Linear);
                painter.draw_image(&self.0, full, ImageSampling::Linear);
                painter.draw_image(&self.0, full, ImageSampling::Nearest);
                painter.with_clip(Rect::new(50.0, 0.0, 50.0, 100.0)?, |painter| {
                    painter.draw_image(&self.1, full, ImageSampling::Nearest);
                });
                Ok(())
            }
        }
        let image = |byte| RasterImage::from_srgba8(1, 1, vec![byte, byte, byte, 255]);
        let mut ui = crate::noto_runtime();
        ui.mount_tree(Element::new("images", Images(image(10)?, image(20)?)))?;
        ui.set_viewport(Viewport::new(100.0, 100.0, 1.0)?)?;
        ui.flush(std::time::Duration::ZERO)?;
        let scene = ui.paint()?;
        assert_eq!(scene.images().len(), 2);
        let (bytes, batches) = geometry(&scene)?;
        let sources: Vec<_> = batches.iter().map(|batch| batch.source).collect();
        assert_eq!(
            sources,
            [
                Source::Image {
                    index: 0,
                    filter: 0
                },
                Source::Image {
                    index: 0,
                    filter: 1
                },
                Source::Image {
                    index: 1,
                    filter: 1
                },
            ]
        );
        assert_eq!(batches[0].range, 0..12, "equal draws share one batch");
        // The clipped image keeps the right half of its source.
        let last = bytes.as_chunks::<32>().0.last().ok_or("no vertices")?;
        let u = f32::from_ne_bytes(last[24..28].try_into()?);
        let x = f32::from_ne_bytes(last[0..4].try_into()?);
        assert_eq!((x, u), (1.0, 1.0));
        let first_clipped = &bytes.as_chunks::<32>().0[18];
        assert_eq!(f32::from_ne_bytes(first_clipped[24..28].try_into()?), 0.5);
        Ok(())
    }

    #[test]
    fn clipped_vertices_are_finite_and_follow_viewport_coordinates()
    -> Result<(), Box<dyn std::error::Error>> {
        struct Huge;
        impl Component for Huge {
            fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
                Ok(())
            }
            fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
                painter.fill_rect(Rect::new(0.0, 0.0, f32::MAX, f32::MAX)?, Color::ACCENT);
                Ok(())
            }
        }
        let mut ui = crate::noto_runtime();
        ui.mount_tree(Element::new("huge", Huge))?;
        ui.set_viewport(Viewport::new(100.0, 100.0, 1.25)?)?;
        ui.flush(std::time::Duration::ZERO)?;
        let bytes = vertices(&ui.paint()?)?;
        assert_eq!(bytes.len(), 6 * 32);
        for vertex in bytes.as_chunks::<32>().0 {
            for component in vertex[..8].as_chunks::<4>().0 {
                let value = f32::from_ne_bytes(*component);
                assert!(value == -1.0 || value == 1.0);
            }
        }
        Ok(())
    }
}

/// The presentation policy every surface shares, the first window's and each added
/// window's: an SDR sRGB format, FIFO presentation and at most two frames queued.
/// On WebGPU, canvas surfaces expose linear 8-bit formats and encode sRGB through
/// an sRGB view format added to `view_formats`.
fn surface_configuration(
    surface: &wgpu::Surface<'_>,
    adapter: &wgpu::Adapter,
    width: u32,
    height: u32,
) -> Result<(wgpu::SurfaceConfiguration, wgpu::TextureFormat), RenderError> {
    let capabilities = surface.get_capabilities(adapter);
    let alpha_mode = surface_alpha(&capabilities.alpha_modes)?;
    let (format, render_format, view_formats) = if let Some(srgb) = capabilities
        .formats
        .iter()
        .copied()
        .find(|format| format.has_srgb_suffix())
    {
        (srgb, srgb, Vec::new())
    } else if cfg!(target_arch = "wasm32") {
        let linear = capabilities
            .formats
            .iter()
            .copied()
            .find(|format| {
                matches!(
                    format,
                    wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm
                )
            })
            .ok_or_else(|| {
                RenderError::UnsupportedGraphics("surface has no SDR 8-bit format".into())
            })?;
        let srgb = linear.add_srgb_suffix();
        (linear, srgb, vec![srgb])
    } else {
        return Err(RenderError::UnsupportedGraphics(
            "surface has no SDR sRGB format".into(),
        ));
    };
    let mut config = surface
        .get_default_config(adapter, width.max(1), height.max(1))
        .ok_or_else(|| {
            RenderError::UnsupportedGraphics(
                "surface has no supported presentation configuration".into(),
            )
        })?;
    config.format = format;
    config.view_formats = view_formats;
    config.alpha_mode = alpha_mode;
    config.present_mode = wgpu::PresentMode::Fifo;
    config.desired_maximum_frame_latency = 2;
    Ok((config, render_format))
}
fn build_pipelines(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    shared: &Shared,
) -> Pipelines {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("pert-ui rectangles"),
        source: wgpu::ShaderSource::Wgsl(include_str!("shaders/rectangles.wgsl").into()),
    });
    let fill = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("pert-ui solid fills"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vertex"),
            compilation_options: Default::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: 32,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x4],
            })],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fragment"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    });
    let shapes = shapes::Pipeline::new(device, format);
    let masks =
        textures::Textures::new(device, format, &shared.masks, Some(&shapes.gradient_layout));
    let images = textures::Textures::new(device, format, &shared.images, None);
    let shadows = shadows::Pipeline::new(device, format);
    let layers = layers::Pipeline::new(device, format);
    let strokes = strokes::Pipelines::new(device, format, &shapes.gradient_layout);
    Pipelines {
        fill,
        shapes,
        shadows,
        layers,
        strokes,
        masks,
        images,
    }
}
#[cfg(not(target_arch = "wasm32"))]
fn create_pipelines(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    shared: &Shared,
) -> Result<Pipelines, RenderError> {
    let error_scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let pipelines = build_pipelines(device, format, shared);
    if let Some(error) = pollster::block_on(error_scope.pop()) {
        return Err(RenderError::Graphics(error.to_string()));
    }
    Ok(pipelines)
}
#[cfg(target_arch = "wasm32")]
async fn create_pipelines_async(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    shared: &Shared,
) -> Result<Pipelines, RenderError> {
    let error_scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let pipelines = build_pipelines(device, format, shared);
    if let Some(error) = error_scope.pop().await {
        return Err(RenderError::Graphics(error.to_string()));
    }
    Ok(pipelines)
}

impl Renderer {
    /// Creates an independent surface sharing this renderer's GPU context.
    ///
    /// Reuses the instance, selected adapter, device, queue, format-keyed pipelines
    /// and the device-wide mask and image texture caches, so equal content drawn
    /// in several windows is uploaded once whatever their surface formats.
    /// Surface configuration, extent, scene and vertex buffer remain local.
    /// `extent` is the new surface's size in physical pixels; an
    /// [empty](PhysicalExtent::is_empty) extent leaves it unconfigured, as for
    /// [`new`](Self::new). Any renderer can outlive the one that created
    /// it. The original notification callback reports shared device errors/loss;
    /// the host must invalidate all related renderers on device loss.
    ///
    /// Call on the owning UI thread after creating the native target. This checks
    /// adapter compatibility and chooses each surface's own sRGB format. Failure
    /// releases provisional resources without changing existing surfaces. Hosts
    /// must prepare this before committing runtime presentation movement.
    ///
    /// # Errors
    /// [`RenderError::Surface`] when the target cannot become a surface,
    /// [`RenderError::UnsupportedGraphics`] when the selected adapter cannot
    /// present to it, it has no sRGB format, or it supports neither opaque nor
    /// premultiplied compositor alpha, [`RenderError::Graphics`] for
    /// pipeline validation failures, and [`RenderError::Limit`] for a size beyond
    /// the device's texture dimension.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn new_surface(
        &self,
        target: impl Into<wgpu::SurfaceTarget<'static>>,
        extent: PhysicalExtent,
    ) -> Result<Self, RenderError> {
        let surface = self
            .instance
            .create_surface(target)
            .map_err(|e| RenderError::Surface(e.to_string()))?;
        if !self.adapter.is_surface_supported(&surface) {
            return Err(RenderError::UnsupportedGraphics(
                "selected adapter does not support the new surface".into(),
            ));
        }
        let (config, render_format) =
            surface_configuration(&surface, &self.adapter, extent.width(), extent.height())?;
        let pipelines = self.shared.pipelines(&self.device, render_format)?;
        let mut renderer = Self {
            shared: self.shared.clone(),
            instance: self.instance.clone(),
            surface,
            adapter: self.adapter.clone(),
            device: self.device.clone(),
            queue: self.queue.clone(),
            config,
            render_format,
            extent: None,
            pipelines,
            vertices: None,
            records: None,
            shadow_records: None,
            layer_records: None,
            gradients: Default::default(),
            atlas: Default::default(),
            layer_atlas: Default::default(),
            mapping: None,
            scene: None,
            rasterizer: Default::default(),
            encoded: Default::default(),
        };
        renderer.resize(extent)?;
        Ok(renderer)
    }
}

#[cfg(test)]
mod text_mask_tests {
    use pert_ui_runtime::{Color, MaskBlend};

    #[test]
    fn text_mask_shader_matches_runtime_contrast_constant() {
        // Verify both solid and gradient text shaders carry the same contrast
        // constant as `MaskBlend::Text::contrast_factor` (for pure black,
        // l = 0 -> k = 0.45).
        let expected_k = MaskBlend::Text.contrast_factor(Color::from_srgb8(0, 0, 0, 255));
        let expected_literal = format!("{expected_k:.2}");
        let expected_expr = format!("let k = {expected_literal} * (1.0 - 2.0 * l);");
        for (name, shader) in [
            ("shaders/masks.wgsl", include_str!("shaders/masks.wgsl")),
            (
                "shaders/gradient_masks.wgsl",
                include_str!("shaders/gradient_masks.wgsl"),
            ),
        ] {
            assert!(
                shader.contains(&expected_expr),
                "{name} contrast constant drifted from MaskBlend::Text ({expected_k})"
            );
        }
    }
}
