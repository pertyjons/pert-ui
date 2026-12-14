//! The presentation seam: how a native window turns scenes into pixels. With
//! the `gpu` feature the default is the GPU renderer, and with `cpu` an
//! application can opt in to frames rendered by `pert_ui_cpu::CpuRenderer` and
//! presented through softbuffer, which creates no GPU device. Without `gpu`
//! (the `desktop-cpu` configuration) every window presents that way and wgpu is
//! not compiled. Backend types stay in this module and in `pert-ui-wgpu`; both
//! paths report `RenderError` so the host's recovery and error policy are the
//! same.
use pert_ui_runtime::{DisplayList, FrameImage};
#[cfg(feature = "gpu")]
use pert_ui_wgpu::Renderer;
#[cfg(feature = "gpu")]
pub(crate) use pert_ui_wgpu::{Frame, Notice, RenderError};
#[cfg(not(feature = "gpu"))]
pub(crate) use software_only::{Frame, Notice, RenderError};
use std::sync::Arc;
use winit::window::Window;

/// The presentation outcomes of `pert-ui-wgpu`, for a build without it: the
/// same variants, so the host handles both configurations with one code path.
/// Software presentation never constructs the GPU-only variants, which the
/// shared host code still matches.
#[cfg(not(feature = "gpu"))]
mod software_only {
    /// Why a window could not be presented.
    #[derive(Clone, Debug, thiserror::Error)]
    pub(crate) enum RenderError {
        #[error(transparent)]
        Drawing(#[from] pert_ui_runtime::SceneError),
        #[error(transparent)]
        Limit(#[from] pert_ui_runtime::LimitError),
        #[error(transparent)]
        Shape(#[from] pert_ui_runtime::ShapePrepareError),
        #[error("the surface has no nonzero extent to render into")]
        Unconfigured,
        #[error("unsupported graphics configuration: {0}")]
        UnsupportedGraphics(String),
        #[error("graphics operation failed: {0}")]
        Graphics(String),
        #[error("presentation surface failed: {0}")]
        Surface(String),
    }
    /// A device notification; software presentation sends none.
    #[derive(Clone, Debug)]
    #[expect(dead_code, reason = "GPU-only notices matched by shared host code")]
    pub(crate) enum Notice {
        Lost(String),
        Error(String),
    }
    /// What one presentation did.
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    #[must_use = "a frame that was not presented needs the host's recovery step"]
    #[expect(
        dead_code,
        reason = "GPU-only frame outcomes matched by shared host code"
    )]
    pub(crate) enum Frame {
        Presented,
        Retry,
        Occluded,
        Recreate,
    }
}

/// One window's presenter.
pub(super) enum Presenter {
    /// The hardware GPU renderer, boxed so a software presenter does not
    /// carry its size.
    #[cfg(feature = "gpu")]
    Gpu(Box<Renderer>),
    /// CPU frames presented through softbuffer.
    #[cfg(feature = "desktop-cpu")]
    Software(Box<software::Software>),
}

impl Presenter {
    /// The first window's presenter: software when the application chose it,
    /// otherwise a new GPU device whose notices go to `notify`.
    pub(super) fn new(
        software: bool,
        display: winit::event_loop::OwnedDisplayHandle,
        window: Arc<Window>,
        width: u32,
        height: u32,
        notify: impl Fn(Notice) + Send + Sync + 'static,
    ) -> Result<Self, RenderError> {
        #[cfg(all(feature = "desktop-cpu", feature = "gpu"))]
        if software {
            return Ok(Self::Software(Box::new(software::Software::new(
                display, window, width, height,
            )?)));
        }
        #[cfg(not(feature = "desktop-cpu"))]
        let _ = (software, display);
        #[cfg(feature = "gpu")]
        return Ok(Self::Gpu(Box::new(Renderer::new(
            window,
            crate::PhysicalExtent::new(width, height),
            notify,
        )?)));
        // Without the GPU renderer every window presents on the CPU.
        #[cfg(not(feature = "gpu"))]
        {
            let _ = (software, notify);
            Ok(Self::Software(Box::new(software::Software::new(
                display, window, width, height,
            )?)))
        }
    }

    /// A presenter of the same kind for another window: a surface on the same
    /// GPU device, or another software surface sharing the same context.
    pub(super) fn new_surface(
        &self,
        window: Arc<Window>,
        width: u32,
        height: u32,
    ) -> Result<Self, RenderError> {
        match self {
            #[cfg(feature = "gpu")]
            Self::Gpu(renderer) => Ok(Self::Gpu(Box::new(
                renderer.new_surface(window, crate::PhysicalExtent::new(width, height))?,
            ))),
            #[cfg(feature = "desktop-cpu")]
            Self::Software(software) => Ok(Self::Software(Box::new(
                software.new_surface(window, width, height)?,
            ))),
        }
    }

    /// Applies a native size; zero in either dimension unconfigures.
    pub(super) fn resize(&mut self, width: u32, height: u32) -> Result<(), RenderError> {
        match self {
            #[cfg(feature = "gpu")]
            Self::Gpu(renderer) => renderer.resize(crate::PhysicalExtent::new(width, height)),
            #[cfg(feature = "desktop-cpu")]
            Self::Software(software) => software.resize(width, height),
        }
    }

    /// Renders and presents `scene`, calling `before_present` just before.
    pub(super) fn render(
        &mut self,
        scene: DisplayList,
        before_present: impl FnOnce(),
    ) -> Result<Frame, RenderError> {
        match self {
            #[cfg(feature = "gpu")]
            Self::Gpu(renderer) => renderer.render(scene, before_present),
            #[cfg(feature = "desktop-cpu")]
            Self::Software(software) => software.render(&scene, before_present),
        }
    }

    /// Recreates the native surface after the presenter asked for it.
    pub(super) fn recreate(&mut self, window: Arc<Window>) -> Result<(), RenderError> {
        match self {
            #[cfg(feature = "gpu")]
            Self::Gpu(renderer) => renderer.recreate(window),
            #[cfg(feature = "desktop-cpu")]
            Self::Software(software) => software.recreate(window),
        }
    }

    /// Renders `scene` for a capture, keeping the background's alpha.
    pub(super) fn render_offscreen(
        &mut self,
        scene: DisplayList,
    ) -> Result<FrameImage, RenderError> {
        match self {
            #[cfg(feature = "gpu")]
            Self::Gpu(renderer) => renderer.render_offscreen(scene),
            #[cfg(feature = "desktop-cpu")]
            Self::Software(software) => software.render_offscreen(&scene),
        }
    }
}

#[cfg(feature = "desktop-cpu")]
mod software {
    use super::*;
    use pert_ui_cpu::{CpuRenderError, CpuRenderer};
    use pert_ui_runtime::LimitError;
    use std::{num::NonZeroU32, rc::Rc};

    /// A softbuffer surface fed by the CPU renderer.
    pub(in crate::platform) struct Software {
        context: Rc<softbuffer::Context<winit::event_loop::OwnedDisplayHandle>>,
        surface: softbuffer::Surface<winit::event_loop::OwnedDisplayHandle, Arc<Window>>,
        renderer: CpuRenderer,
        /// The configured size, or `None` while either dimension is zero.
        extent: Option<(NonZeroU32, NonZeroU32)>,
    }

    fn surface_on(
        context: &softbuffer::Context<winit::event_loop::OwnedDisplayHandle>,
        window: Arc<Window>,
    ) -> Result<softbuffer::Surface<winit::event_loop::OwnedDisplayHandle, Arc<Window>>, RenderError>
    {
        softbuffer::Surface::new(context, window).map_err(unsupported)
    }

    /// A platform softbuffer cannot drive is an unsupported configuration;
    /// other failures are surface failures.
    fn unsupported(error: softbuffer::SoftBufferError) -> RenderError {
        match error {
            softbuffer::SoftBufferError::UnsupportedDisplayPlatform { .. }
            | softbuffer::SoftBufferError::UnsupportedWindowPlatform { .. } => {
                RenderError::UnsupportedGraphics(format!("software presentation: {error}"))
            }
            error => RenderError::Surface(format!("software presentation: {error}")),
        }
    }

    /// The CPU renderer's refusals in the GPU renderer's terms, so the host
    /// treats both alike; a too large frame is the presenting kind of limit.
    fn presenting(error: CpuRenderError) -> RenderError {
        match error {
            CpuRenderError::Drawing(error) => RenderError::Drawing(error),
            CpuRenderError::Limit(limit) => RenderError::Limit(limit),
            CpuRenderError::Shape(error) => RenderError::Shape(error),
            CpuRenderError::Unsupported => RenderError::UnsupportedGraphics(error.to_string()),
            error => RenderError::Graphics(error.to_string()),
        }
    }

    impl Software {
        pub(in crate::platform) fn new(
            display: winit::event_loop::OwnedDisplayHandle,
            window: Arc<Window>,
            width: u32,
            height: u32,
        ) -> Result<Self, RenderError> {
            let context = Rc::new(softbuffer::Context::new(display).map_err(unsupported)?);
            Self::with_context(context, window, width, height)
        }

        pub(in crate::platform) fn new_surface(
            &self,
            window: Arc<Window>,
            width: u32,
            height: u32,
        ) -> Result<Self, RenderError> {
            Self::with_context(self.context.clone(), window, width, height)
        }

        fn with_context(
            context: Rc<softbuffer::Context<winit::event_loop::OwnedDisplayHandle>>,
            window: Arc<Window>,
            width: u32,
            height: u32,
        ) -> Result<Self, RenderError> {
            let surface = surface_on(&context, window)?;
            let mut software = Self {
                context,
                surface,
                renderer: CpuRenderer::new(),
                extent: None,
            };
            software.resize(width, height)?;
            Ok(software)
        }

        pub(in crate::platform) fn resize(
            &mut self,
            width: u32,
            height: u32,
        ) -> Result<(), RenderError> {
            let (Some(w), Some(h)) = (NonZeroU32::new(width), NonZeroU32::new(height)) else {
                self.extent = None;
                return Ok(());
            };
            let fits = u64::from(width)
                .checked_mul(u64::from(height))
                .and_then(|pixels| pixels.checked_mul(4))
                .is_some_and(|bytes| bytes <= FrameImage::MAX_BYTES as u64);
            if !fits {
                // The previous configuration stays, as a GPU surface keeps
                // its own past the device limit.
                return Err(RenderError::Limit(LimitError::FrameSize { width, height }));
            }
            self.surface.resize(w, h).map_err(unsupported)?;
            self.extent = Some((w, h));
            Ok(())
        }

        pub(in crate::platform) fn render(
            &mut self,
            scene: &DisplayList,
            before_present: impl FnOnce(),
        ) -> Result<Frame, RenderError> {
            if self.extent.is_none() {
                return Ok(Frame::Occluded);
            }
            let frame = match self.renderer.render_opaque(scene) {
                Ok(frame) => frame,
                Err(CpuRenderError::EmptyViewport) => return Ok(Frame::Occluded),
                Err(error) => return Err(presenting(error)),
            };
            // The frame has the viewport's physical extent, which the host set
            // from the same native size; present it at its own size if a
            // resize is still in flight.
            let (Some(width), Some(height)) = (
                NonZeroU32::new(frame.width()),
                NonZeroU32::new(frame.height()),
            ) else {
                return Ok(Frame::Occluded);
            };
            if self.extent != Some((width, height)) {
                self.surface.resize(width, height).map_err(unsupported)?;
                self.extent = Some((width, height));
            }
            let mut buffer = self.surface.buffer_mut().map_err(unsupported)?;
            // Opaque sRGB bytes packed as softbuffer's 0x00RRGGBB.
            let (pixels, _) = frame.pixels().as_chunks::<4>();
            for (target, [red, green, blue, _]) in buffer.iter_mut().zip(pixels) {
                *target = u32::from(*red) << 16 | u32::from(*green) << 8 | u32::from(*blue);
            }
            before_present();
            buffer.present().map_err(unsupported)?;
            Ok(Frame::Presented)
        }

        pub(in crate::platform) fn recreate(
            &mut self,
            window: Arc<Window>,
        ) -> Result<(), RenderError> {
            self.surface = surface_on(&self.context, window)?;
            if let Some((width, height)) = self.extent {
                self.surface.resize(width, height).map_err(unsupported)?;
            }
            Ok(())
        }

        pub(in crate::platform) fn render_offscreen(
            &mut self,
            scene: &DisplayList,
        ) -> Result<FrameImage, RenderError> {
            self.renderer.render(scene).map_err(|error| match error {
                CpuRenderError::EmptyViewport => RenderError::Unconfigured,
                error => presenting(error),
            })
        }
    }
}
