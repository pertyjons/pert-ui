//! The presentation surface, frame submission and offscreen captures.

use crate::{EncodedFrame, RenderError, SceneRenderer, SceneShared, TargetLoad, TargetSpec};
use pert_ui_scene::{DisplayList, LimitError, PhysicalExtent};
use std::{sync::Arc, time::Duration};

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

/// Hardware adapter for the backend-independent [`DisplayList`] contract.
///
/// Owns GPU resources and a native surface, but no event loop, UI runtime or timers.
/// The standalone `pert-ui` facade selects this adapter automatically. Advanced
/// hosts may integrate it directly, or use [`SceneShared`] and [`SceneRenderer`]
/// when supplying their own `wgpu::Device`, `wgpu::Queue`, and render target.
/// Only this explicit backend crate exposes wgpu
/// surface interop; the runtime and ordinary facade APIs contain no wgpu types.
/// A stroke is covered on the GPU: it is prepared with
/// [`pert_ui_scene::PreparedStroke`], which flattens its curves, into
/// segment records, one quad per
/// segment writes its coverage into the stroke's region of a half-float
/// coverage page in a pass before the scene's, and the scene pass draws the
/// stroke's covered tiles from that page. No mask is rasterized or uploaded
/// for it, and the pages keep their coverage while the frame's strokes do
/// not change. Fills use a retained CPU coverage fallback; original paths stay in the public scene. A
/// [`DrawCommand::DrawShape`](pert_ui_scene::DrawCommand::DrawShape) is prepared with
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
    shared: SceneShared,
    instance: wgpu::Instance,
    pub(crate) surface: wgpu::Surface<'static>,
    pub(crate) adapter: wgpu::Adapter,
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    // The surface's format and presentation policy; its size is the last
    // configured extent and meaningful only while `extent` is `Some`.
    pub(crate) config: wgpu::SurfaceConfiguration,
    // The sRGB attachment view format rendered into (`config.format` on native
    // surfaces; an sRGB view format on WebGPU canvases whose swapchain format
    // is linear).
    render_format: wgpu::TextureFormat,
    // The configured nonzero extent, `None` until the first nonzero resize and
    // after a resize to zero.
    pub(crate) extent: Option<PhysicalExtent>,
    pub(crate) scene_renderer: SceneRenderer,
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
    /// the budget is refused with [`crate::LimitError::StrokeCoverage`].
    pub const STROKE_COVERAGE_BUDGET: u64 = SceneRenderer::STROKE_COVERAGE_BUDGET;

    /// Byte budget for isolated layer atlas textures (256 MiB); scenes
    /// exceeding it fail with [`crate::LimitError::LayerBudget`].
    ///
    /// Layers are packed per nesting depth into 64-pixel-aligned pages capped
    /// at the frame extent per axis. Sibling layers at the same depth do not
    /// alias atlas pixels, so their packed areas sum toward this budget.
    pub const LAYER_BUDGET: u64 = SceneRenderer::LAYER_BUDGET;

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
        let shared = SceneShared::new(device.clone(), [render_format])?;
        let scene_renderer = SceneRenderer::new(&shared, render_format)?;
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
            scene_renderer,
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
        let shared = SceneShared::new_async(device.clone(), [render_format]).await?;
        let scene_renderer = SceneRenderer::new_async(&shared, render_format).await?;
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
            scene_renderer,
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
    /// The longest surface side in physical pixels the device supports;
    /// [`Self::resize`] rejects an extent with a longer one.
    #[must_use]
    pub fn max_surface_side(&self) -> u32 {
        self.device.limits().max_texture_dimension_2d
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
    /// [`RenderError::Limit`] with [`LimitError::SurfaceExtent`](crate::LimitError::SurfaceExtent)
    /// when a dimension exceeds the device's texture dimension; the previous
    /// configuration stays. Asynchronous GPU failures are delivered to the
    /// startup notification callback.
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

    pub(crate) fn presentation_destination(&self) -> Destination {
        match self.config.alpha_mode {
            wgpu::CompositeAlphaMode::Opaque => Destination::Opaque,
            _ => Destination::Premultiplied,
        }
    }

    pub(crate) fn encode(
        &self,
        view: &wgpu::TextureView,
        destination: Destination,
    ) -> Result<(wgpu::CommandEncoder, EncodedFrame), RenderError> {
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let frame = self
            .scene_renderer
            .encode(&mut encoder, view, destination.target_load())?;
        Ok((encoder, frame))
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
    ///   [`ResourceKind::scene_budget_bytes`](crate::ResourceKind::scene_budget_bytes), a resource exceeds the device texture
    ///   dimension, its vertices exceed the device buffer or a `u32` draw range,
    ///   its shape, gradient or stroke records exceed the device's storage buffer
    ///   binding size ([`LimitError::ShapeRecords`](crate::LimitError::ShapeRecords),
    ///   [`LimitError::GradientRecords`](crate::LimitError::GradientRecords),
    ///   [`LimitError::StrokeRecords`](crate::LimitError::StrokeRecords)), or the coverage pages of its strokes
    ///   exceed [`Renderer::STROKE_COVERAGE_BUDGET`]
    ///   ([`LimitError::StrokeCoverage`](crate::LimitError::StrokeCoverage)).
    /// - [`RenderError::Shape`] when a shape cannot be prepared for the frame:
    ///   its geometry lies beyond the range that can be evaluated, or it is
    ///   malformed.
    /// - [`RenderError::Drawing`] when the vector fallback cannot flatten or
    ///   rasterize a path, a gradient or stroke cannot be prepared (beyond the
    ///   evaluation range or over its tile budgets), or the scene contains a
    ///   `DrawExternalTexture` command (the surface-owning `Renderer` has no
    ///   external texture registry and reports
    ///   [`pert_ui_scene::SceneError::UnresolvedExternalTexture`]; use
    ///   [`SceneRenderer`] for host-owned external textures).
    /// - [`RenderError::UnsupportedGraphics`] for a drawing command or sampling
    ///   mode, added by a newer runtime, that this adapter does not know.
    /// - [`RenderError::Graphics`] when the scene breaks an internal invariant,
    ///   such as a dangling resource reference.
    ///
    /// A failed preparation presents nothing; the next call prepares from scratch.
    /// Acquisition validation and other GPU errors arrive through the
    /// notification callback supplied when constructing the renderer.
    pub fn render(
        &mut self,
        scene: DisplayList,
        before_present: impl FnOnce(),
    ) -> Result<Frame, RenderError> {
        if self.extent.is_none() {
            return Ok(Frame::Occluded);
        }
        self.prepare_scene(scene)?;
        self.scene_renderer.preflight_external_textures(None)?;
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
        let (encoder, encoded) = self.encode(&view, self.presentation_destination())?;
        let submitted = self.queue.submit([encoder.finish()]);
        #[cfg(not(target_arch = "wasm32"))]
        if submitted.is_some() {
            self.scene_renderer.mark_submitted(encoded);
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = submitted;
            self.scene_renderer.mark_submitted(encoded);
        }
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
            self.scene_renderer.preflight_external_textures(None)?;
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
            let (mut encoder, encoded) = self.encode(&view, Destination::Premultiplied)?;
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
            let submitted = self.queue.submit([encoder.finish()]);
            if submitted.is_some() {
                self.scene_renderer.mark_submitted(encoded);
            }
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

    pub(crate) fn prepare_scene(&mut self, scene: DisplayList) -> Result<(), RenderError> {
        let extent = self.extent.unwrap_or(PhysicalExtent::new(0, 0));
        self.scene_renderer
            .prepare_owned(&self.queue, scene, TargetSpec::full(extent))
    }

    #[cfg(test)]
    pub(crate) fn prepare_rasterized(&mut self, scene: DisplayList) -> Result<(), RenderError> {
        let extent = self.extent.unwrap_or(PhysicalExtent::new(0, 0));
        self.scene_renderer
            .prepare_rasterized(&self.queue, scene, TargetSpec::full(extent), None)
    }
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
        let scene_renderer = SceneRenderer::new(&self.shared, render_format)?;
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
            scene_renderer,
        };
        renderer.resize(extent)?;
        Ok(renderer)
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
pub(crate) fn readback_row_bytes(width: u32, unrestricted: bool) -> usize {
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
pub(crate) fn unpack_readback(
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

// The backend each supported platform enables; the crate root rejects other
// targets at compile time.
pub(crate) fn backend() -> wgpu::Backends {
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

pub(crate) fn acquired(
    texture: wgpu::CurrentSurfaceTexture,
) -> Result<(wgpu::SurfaceTexture, bool), Frame> {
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

// The compositor contract applies only to presentation. Captures always retain
// linear-premultiplied RGB before sRGB encoding, independently of the window.
#[derive(Clone, Copy)]
pub(crate) enum Destination {
    Opaque,
    Premultiplied,
}
impl Destination {
    pub(crate) fn target_load(self) -> TargetLoad {
        match self {
            Self::Opaque => TargetLoad::ClearOpaque,
            Self::Premultiplied => TargetLoad::ClearPremultiplied,
        }
    }
}
pub(crate) fn surface_alpha(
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
    let (format, render_format, view_formats) = if let Some(srgb) =
        capabilities.formats.iter().copied().find(|format| {
            matches!(
                format,
                wgpu::TextureFormat::Bgra8UnormSrgb | wgpu::TextureFormat::Rgba8UnormSrgb
            )
        }) {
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

// Rejects an extent beyond the device's 2D texture dimension.
fn check_extent(device: &wgpu::Device, width: u32, height: u32) -> Result<(), LimitError> {
    let max = device.limits().max_texture_dimension_2d;
    if width > max || height > max {
        return Err(LimitError::SurfaceExtent { width, height, max });
    }
    Ok(())
}

#[cfg(test)]
mod acquisition_tests;
