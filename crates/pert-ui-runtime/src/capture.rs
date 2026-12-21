//! Screenshots of a window, a view or a widget, from the application's own
//! rendered output.
//!
//! A [`CaptureRequest`] names its target with the same identities inspection
//! uses and is answered with a [`Capture`]: an owned image of the target's
//! visible rendered region at the window's physical scale, with the logical
//! region, clipping and frame it describes. The runtime resolves the target
//! and crops; the host renders the frame, because only its renderer has the
//! pixels. A host declares that it can with
//! [`Runtime::set_capture_support`](crate::Runtime::set_capture_support) and
//! completes each [`CaptureJob`] it is handed; the default native `App` does.
//! Without a host that renders, every request is answered
//! [`CaptureError::Unsupported`], never left waiting.
//! [`docs/contracts.md`] records the contract.
//!
//! [`docs/contracts.md`]: https://github.com/pertyjons/pert-ui/blob/main/docs/contracts.md

use crate::host::HostIntegration;
use crate::{CaptureRenderError, DisplayList, FrameError, FrameImage, Runtime};
use pert_ui_scene::CaptureHost;
use std::time::Duration;

/// What a capture is of.
///
/// Targets use inspection's identities, so a tool captures what it just
/// queried: a window by [`WindowInspection::id`](crate::WindowInspection::id),
/// a component by [`ComponentInspection::id`](crate::ComponentInspection::id)
/// or by its addressable key path. An incarnation never retargets: a
/// replacement mounted under the same key is a different component and the
/// request for the old one is answered [`CaptureError::UnknownTarget`].
/// Whole-display capture is a separate operating-system service that this
/// library does not provide; a whole window is [`Self::Window`].
///
/// With the `serde` feature it implements `Serialize` and `Deserialize`.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Deserialize, serde::Serialize),
    serde(deny_unknown_fields)
)]
#[non_exhaustive]
pub enum CaptureTarget {
    /// One native presentation root, whole.
    Window(u64),
    /// A rectangle of one native presentation root, in its logical window
    /// coordinates, such as part of a view. The part inside the window is
    /// captured, and [`Capture::clipped`] reports whether the request reached
    /// beyond it. With the `serde` feature its numbers are encoded like the
    /// other diagnostic floats, so a non-finite one survives a round trip and
    /// is then refused as [`CaptureError::InvalidRegion`].
    Region {
        /// The window, [`WindowInspection::id`](crate::WindowInspection::id).
        window: u64,
        /// Left edge in logical pixels.
        #[cfg_attr(feature = "serde", serde(with = "crate::serde_float::f32"))]
        x: f32,
        /// Top edge in logical pixels.
        #[cfg_attr(feature = "serde", serde(with = "crate::serde_float::f32"))]
        y: f32,
        /// Width in logical pixels.
        #[cfg_attr(feature = "serde", serde(with = "crate::serde_float::f32"))]
        width: f32,
        /// Height in logical pixels.
        #[cfg_attr(feature = "serde", serde(with = "crate::serde_float::f32"))]
        height: f32,
    },
    /// One mounted component's visible rendered region.
    Component(u64),
    /// The component at this addressable key path, as
    /// [`Selector::path`](crate::Selector::path) finds it.
    Path(Vec<String>),
}

impl CaptureTarget {
    /// The whole of `window`, by the identity inspection reports for it,
    /// [`NativeWindowId::id`](crate::NativeWindowId::id); for example the main
    /// window, [`Runtime::primary_window`](crate::Runtime::primary_window).
    ///
    /// The request keeps the portable number, not the UI-local handle, so it
    /// can still travel through an
    /// [`InspectionClient`](crate::InspectionClient) and serialize. A window
    /// that has closed by the time the request is served is answered
    /// [`CaptureError::UnknownTarget`]. The number identifies a window of one
    /// runtime only: a request built from another runtime's window can name an
    /// unrelated window of this one.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{CaptureTarget, Runtime};
    /// let ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let main = ui.primary_window();
    /// assert_eq!(CaptureTarget::window(&main), CaptureTarget::Window(main.id()));
    /// ```
    #[must_use]
    pub fn window(window: &crate::NativeWindowId) -> Self {
        Self::Window(window.id())
    }
    /// The rectangle `area` of `window`, in its logical window coordinates, as
    /// [`Self::Region`]; identity as for [`Self::window`].
    #[must_use]
    pub fn region(window: &crate::NativeWindowId, area: crate::Rect) -> Self {
        Self::Region {
            window: window.id(),
            x: area.x(),
            y: area.y(),
            width: area.width(),
            height: area.height(),
        }
    }
}

/// A request for a screenshot.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::{CaptureRequest, CaptureTarget};
/// let request = CaptureRequest::new(CaptureTarget::Path(vec!["mixer".into()])).include_overlay(true);
/// assert!(request.overlay_included());
/// ```
///
/// With the `serde` feature it implements `Serialize` and `Deserialize`.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Deserialize, serde::Serialize),
    serde(deny_unknown_fields)
)]
#[must_use]
pub struct CaptureRequest {
    target: CaptureTarget,
    include_overlay: bool,
}

impl CaptureRequest {
    /// A request for `target` without development overlays.
    pub const fn new(target: CaptureTarget) -> Self {
        Self {
            target,
            include_overlay: false,
        }
    }
    /// Whether the active [`DebugOverlay`](crate::DebugOverlay), if any, is
    /// drawn into the image. Off by default: a screenshot shows what the
    /// user sees without diagnostic marks, whatever the overlay setting.
    pub const fn include_overlay(mut self, include: bool) -> Self {
        self.include_overlay = include;
        self
    }
    /// The target.
    #[must_use]
    pub const fn target(&self) -> &CaptureTarget {
        &self.target
    }
    /// Whether overlays are drawn.
    #[must_use]
    pub const fn overlay_included(&self) -> bool {
        self.include_overlay
    }
}

/// Why a capture was not produced. Each is a distinct outcome; a request is
/// never answered with a different target or a stale image.
///
/// With the `serde` feature, portable outcomes and backend diagnostics retain
/// their serialized representation. [`Self::Runtime`] and [`Self::Drawing`]
/// contain owned Rust causes, including application errors, and deliberately
/// reject serialization and deserialization. Applications define their own
/// transport DTO when they need to send these causes over a protocol.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[cfg_attr(feature = "serde", derive(serde::Deserialize, serde::Serialize))]
#[non_exhaustive]
pub enum CaptureError {
    /// No host has declared that it renders captures; a headless runtime, or
    /// a custom host that has not called `Runtime::set_capture_support`. The
    /// message names that call and, for a test, the CPU renderer's
    /// `CpuRenderer::serve_captures` (the facade's `cpu` feature), which
    /// renders the pending captures without a display or GPU once support is
    /// declared.
    #[error(
        "this host does not render captures; a host that renders them calls \
         `Runtime::set_capture_support(true)`, and a test without a display does that and \
         then serves them with `CpuRenderer::serve_captures` (the `cpu` feature)"
    )]
    Unsupported,
    /// The window, component or path does not name a mounted target.
    #[error("the capture target is not mounted")]
    UnknownTarget,
    /// A [`CaptureTarget::Region`] is not a finite rectangle with a
    /// nonnegative size.
    #[error("the capture region is not a valid rectangle")]
    InvalidRegion,
    /// The target is not presented: hidden, in a window that is not
    /// presentable, or clipped away entirely.
    #[error("the capture target is not visible")]
    Hidden,
    /// Layout has not produced the target's bounds yet.
    #[error("the capture target has not been measured")]
    Unmeasured,
    /// The window's surface was not available to render: occluded, lost or
    /// not yet created. Ask again once it presents.
    #[error("the window's surface is unavailable")]
    SurfaceUnavailable,
    /// The image would exceed [`FrameImage::MAX_BYTES`]:
    /// [`LimitError::FrameSize`](crate::LimitError::FrameSize) with the
    /// dimensions it would have. A host reports a renderer's frame limit the
    /// same way.
    #[error(transparent)]
    Limit(crate::LimitError),
    /// A shape command could not be prepared for the frame: its geometry
    /// lies outside the range a renderer evaluates, or it is malformed.
    #[error(transparent)]
    Shape(crate::ShapePrepareError),
    /// [`Runtime::MAX_PENDING_CAPTURES`](crate::Runtime::MAX_PENDING_CAPTURES)
    /// captures are already waiting for the host; wait for one, then ask
    /// again.
    #[error("too many captures are pending")]
    Busy,
    /// A runtime operation failed. The owned cause preserves application errors
    /// and can be matched without parsing diagnostic text.
    #[cfg_attr(feature = "serde", serde(skip))]
    #[error(transparent)]
    Runtime(#[from] crate::RuntimeError),
    /// Drawing the scene failed. Conversion from [`crate::DrawError`] moves
    /// its runtime causes into [`Self::Runtime`]; other drawing failures stay here.
    /// Custom hosts should use `From` or `?` for this normalization. The library
    /// never produces `Drawing(DrawError::Runtime(_))`.
    #[cfg_attr(feature = "serde", serde(skip))]
    #[error(transparent)]
    Drawing(crate::DrawError),
    /// A frame the host supplied does not fit what was asked of it: a
    /// renderer's mistake that the library detects. The cause keeps the
    /// dimensions involved.
    #[error(transparent)]
    Frame(FrameError),
    /// Backend-specific diagnostics from rendering.
    #[error("capture rendering failed: {0}")]
    Backend(String),
}

impl From<CaptureError> for crate::RuntimeError {
    /// Carries a capture failure out of an application callback with `?`, as
    /// [`RuntimeError::Application`](crate::RuntimeError::Application) holding
    /// the whole error, downcastable through
    /// [`ApplicationError::downcast_ref`](crate::ApplicationError::downcast_ref).
    /// [`CaptureError::Runtime`] becomes the runtime error it holds, so a runtime
    /// failure keeps one form. This is the error policy's callback-boundary
    /// exception; see [`RuntimeError`](crate::RuntimeError).
    fn from(error: CaptureError) -> Self {
        match error {
            CaptureError::Runtime(error) => error,
            error => Self::Application(crate::ApplicationError::new(error)),
        }
    }
}
impl From<FrameError> for CaptureError {
    fn from(error: FrameError) -> Self {
        match error {
            FrameError::Limit(limit) => Self::Limit(limit),
            FrameError::EmptyRegion => Self::Hidden,
            error => Self::Frame(error),
        }
    }
}

impl From<crate::SceneError> for CaptureError {
    fn from(error: crate::SceneError) -> Self {
        Self::from(crate::DrawError::from(error))
    }
}

impl From<CaptureRenderError> for CaptureError {
    fn from(error: CaptureRenderError) -> Self {
        match error {
            CaptureRenderError::Scene(error) => Self::from(crate::DrawError::from(error)),
            CaptureRenderError::Limit(limit) => Self::Limit(limit),
            CaptureRenderError::Shape(error) => Self::Shape(error),
            CaptureRenderError::SurfaceUnavailable => Self::SurfaceUnavailable,
            CaptureRenderError::Backend(message) => Self::Backend(message),
            other => Self::Backend(other.to_string()),
        }
    }
}

impl CaptureHost for Runtime {
    type Job = CaptureJob;
    type Error = CaptureError;

    fn pending_captures(&self) -> Vec<Self::Job> {
        <Self as HostIntegration>::pending_captures(self)
    }

    fn capture_scene(&mut self, job: &Self::Job) -> Result<DisplayList, Self::Error> {
        <Self as HostIntegration>::capture_scene(self, job)
    }

    fn complete_capture(
        &mut self,
        job: &Self::Job,
        frame: Result<FrameImage, Self::Error>,
    ) -> bool {
        <Self as HostIntegration>::complete_capture(self, job, frame)
    }
}

impl From<crate::DrawError> for CaptureError {
    fn from(error: crate::DrawError) -> Self {
        match error {
            crate::DrawError::Runtime(error) => Self::Runtime(error),
            error => Self::Drawing(error),
        }
    }
}

/// A finished screenshot.
///
/// With the `serde` feature it implements `Serialize` and `Deserialize`.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Deserialize, serde::Serialize),
    serde(deny_unknown_fields)
)]
pub struct Capture {
    /// The requested target.
    pub target: CaptureTarget,
    /// The window incarnation the image comes from,
    /// [`WindowInspection::id`](crate::WindowInspection::id).
    pub window: u64,
    /// The component the image shows, for component and path targets.
    pub component: Option<u64>,
    /// The captured logical region in window coordinates, `x, y, width,
    /// height`: the target's visible rendered intersection with its clip and
    /// the window. With the `serde` feature it is encoded like the other
    /// diagnostic floats: a non-finite value is explicit text, and a finite
    /// number too large for an `f32` is rejected.
    #[cfg_attr(feature = "serde", serde(with = "crate::serde_float::array4"))]
    pub region: [f32; 4],
    /// Whether the target's own bounds extend beyond `region`, so the image
    /// shows only part of it.
    pub clipped: bool,
    /// Physical pixels per logical pixel, including application zoom. The
    /// image's size is `region` mapped onto the frame, with each edge rounded
    /// outward to the pixel grid and then clamped to the frame. The mapping is
    /// the frame's physical extent over the window's logical size on each axis:
    /// this scale, except that a host-supplied physical extent can make it
    /// differ in the last digits. Serialized like
    /// [`Self::region`].
    #[cfg_attr(feature = "serde", serde(with = "crate::serde_float::f64"))]
    pub scale: f64,
    /// The runtime clock of the flush whose state the frame shows.
    pub at: Duration,
    /// Whether a development overlay was drawn into the image: the request
    /// asked for it, one was active, and the build has debug assertions.
    pub overlay: bool,
    /// The pixels.
    pub image: FrameImage,
}

/// Work a host does for one accepted capture: render this window's current
/// scene, with or without overlays, and hand the frame back.
///
/// `HostIntegration::pending_captures` lists them; the host renders each with
/// the scene `HostIntegration::capture_scene` gives it and completes it with
/// `HostIntegration::complete_capture`. A job stays listed until completed, so a host
/// that cannot render a window right now (occluded, lost surface) completes
/// it with [`CaptureError::SurfaceUnavailable`] rather than leaving it.
///
/// Only the runtime creates jobs, so a job always describes a request that
/// runtime accepted; `capture_scene` refuses, and `complete_capture` ignores,
/// one that is no longer pending, or that another runtime listed even when
/// its id, window and overlay flag are the same. Two jobs are equal only when they are the same runtime's job
/// for the same request.
#[derive(Clone)]
pub struct CaptureJob {
    pub(crate) id: u64,
    pub(crate) window: u64,
    pub(crate) include_overlay: bool,
    /// The identity of the admitted request, shared with the runtime's
    /// pending entry: ids, windows and flags repeat across runtimes.
    pub(crate) request: std::sync::Arc<()>,
}
impl PartialEq for CaptureJob {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.request, &other.request)
            && (self.id, self.window, self.include_overlay)
                == (other.id, other.window, other.include_overlay)
    }
}
impl Eq for CaptureJob {}
impl std::fmt::Debug for CaptureJob {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CaptureJob")
            .field("id", &self.id)
            .field("window", &self.window)
            .field("include_overlay", &self.include_overlay)
            .finish_non_exhaustive()
    }
}
impl CaptureJob {
    /// The job's number, never reused by the runtime that listed it, for
    /// logging and matching listings. Another runtime numbers its jobs alike,
    /// so `capture_scene` and `complete_capture` take the job itself, which
    /// also identifies its runtime's request.
    #[must_use]
    pub const fn id(&self) -> u64 {
        self.id
    }
    /// The window to render, [`WindowInspection::id`](crate::WindowInspection::id).
    #[must_use]
    pub const fn window(&self) -> u64 {
        self.window
    }
    /// Whether the scene for it includes overlays.
    #[must_use]
    pub const fn include_overlay(&self) -> bool {
        self.include_overlay
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The refusal a test meets without a capture host names the call that
    /// declares support and the CPU renderer's route.
    #[test]
    fn unsupported_names_the_declaration_and_the_cpu_route() {
        assert_eq!(
            CaptureError::Unsupported.to_string(),
            "this host does not render captures; a host that renders them calls \
             `Runtime::set_capture_support(true)`, and a test without a display does that \
             and then serves them with `CpuRenderer::serve_captures` (the `cpu` feature)"
        );
    }
}
