//! Scene errors and the renderer-to-host capture contract.

use crate::{
    DisplayList, ExternalTextureId, FrameImage, GeometryError, GradientError, GradientId, ImageId,
    LimitError, MaskId, PathError, ShapePrepareError, StrokePrepareError, VectorId,
};

/// Invalid scene data, missing resource reference, or vector/stroke/layer
/// preparation failure.
///
/// Focused scene constructors such as [`Color::from_linear`](crate::Color::from_linear),
/// [`MaskImage::new`](crate::MaskImage::new),
/// [`RasterImage::from_srgba8`](crate::RasterImage::from_srgba8),
/// [`DisplayList::rasterized`] and [`VectorRasterizer::prepare`](crate::VectorRasterizer::prepare)
/// return this error. Renderers (`pert-ui-cpu`, `pert-ui-wgpu`) and the
/// runtime's `DrawError` wrap it transparently.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum SceneError {
    /// Linear RGBA channels must be finite and within zero through one.
    #[error("color channels must be finite and within 0..=1")]
    InvalidColor,
    /// A [`MaskImage`](crate::MaskImage) or [`RasterImage`](crate::RasterImage)
    /// was given a zero dimension, a byte count that does not match its
    /// dimensions, or more pixel data than its type admits. The fields hold
    /// what was passed.
    #[error(
        "a {width}×{height} image with {bytes} bytes has a zero dimension, a mismatched byte count or too many pixels"
    )]
    InvalidImage {
        /// The rejected width in pixels.
        width: u32,
        /// The rejected height in pixels.
        height: u32,
        /// The number of bytes supplied.
        bytes: usize,
    },
    /// A coverage mask that drawing needs would exceed
    /// [`MaskImage::MAX_PIXELS`](crate::MaskImage::MAX_PIXELS). Vector coverage
    /// is cropped to its clip first, so drawing a vector smaller or clipping it
    /// avoids this. Shapes, arcs and triangles need no mask and never report it.
    #[error("a coverage mask would exceed its size limit")]
    CoverageTooLarge,
    /// A command refers to a vector its display list does not hold, as an ID
    /// copied from another scene would. The message names the ID's index.
    #[error("a command refers to vector {} missing from its scene", .0.index())]
    MissingVector(VectorId),
    /// A command refers to a coverage mask its display list does not hold.
    /// The message names the ID's index.
    #[error("a command refers to mask {} missing from its scene", .0.index())]
    MissingMask(MaskId),
    /// A command refers to an image its display list does not hold. The
    /// message names the ID's index.
    #[error("a command refers to image {} missing from its scene", .0.index())]
    MissingImage(ImageId),
    /// A [`DrawCommand::DrawExternalTexture`](crate::DrawCommand::DrawExternalTexture)
    /// command refers to a host-owned external texture that is not registered
    /// with (or could not be resolved by) the renderer.
    #[error("external texture {} is not registered with the renderer", .0.raw())]
    UnresolvedExternalTexture(ExternalTextureId),
    /// Gradient resource is absent from the owning scene.
    #[error("missing gradient resource {0:?}")]
    MissingGradient(GradientId),
    /// Gradient description or placement is invalid.
    #[error(transparent)]
    Gradient(#[from] GradientError),
    /// A vector path or stroke style was rejected.
    #[error(transparent)]
    Path(#[from] PathError),
    /// Covering a fill at its raster scale would take more than
    /// [`VectorRasterizer::MAX_COVERAGE_WORK`](crate::VectorRasterizer::MAX_COVERAGE_WORK)
    /// sub-scanline steps, as a long path crossing the mask's height many
    /// times does. Draw fewer points, a shorter vertical extent, or clip it.
    /// A stroke reports this instead when it exceeds
    /// [`PreparedStroke::MAX_SEGMENTS`](crate::PreparedStroke::MAX_SEGMENTS),
    /// [`PreparedStroke::MAX_TILE_REFERENCES`](crate::PreparedStroke::MAX_TILE_REFERENCES)
    /// or [`PreparedStroke::MAX_TILE_SEGMENTS`](crate::PreparedStroke::MAX_TILE_SEGMENTS),
    /// as thousands of segments crossing the same few pixels do, whether a
    /// renderer covers it or the fallback samples it into a mask.
    #[error("vector coverage exceeds its work budget")]
    TooComplex,
    /// A stroke could not be prepared for the frame: its geometry lies
    /// outside the range a renderer evaluates.
    #[error(transparent)]
    Stroke(#[from] StrokePrepareError),
    /// A display list contained unbalanced `PushLayer`/`PopLayer` commands.
    #[error("unbalanced isolated layer commands in display list")]
    InvalidLayer,
    /// Invalid geometry value encountered while preparing scene resources.
    #[error(transparent)]
    Geometry(#[from] GeometryError),
}

/// Failure reported by a backend renderer when completing a capture job for a
/// [`CaptureHost`].
///
/// This bridges backend-specific renderer errors (such as `pert-ui-cpu`'s
/// `CpuRenderError`) to host capture errors (such as `pert-ui-runtime`'s
/// `CaptureError`) without coupling renderers to the UI runtime crate.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum CaptureRenderError {
    /// Preparing the scene's geometry, gradients or layers failed.
    #[error(transparent)]
    Scene(#[from] SceneError),
    /// A frame, layer or resource budget was exceeded.
    #[error(transparent)]
    Limit(#[from] LimitError),
    /// A shape command could not be prepared for the frame.
    #[error(transparent)]
    Shape(#[from] ShapePrepareError),
    /// The viewport or presentation surface is currently unavailable.
    #[error("the target surface is unavailable")]
    SurfaceUnavailable,
    /// Backend-specific diagnostic text.
    #[error("capture rendering failed: {0}")]
    Backend(String),
}

/// Host interface driven by a renderer when completing pending capture jobs.
///
/// `pert-ui-runtime`'s `Runtime` implements this trait so renderers such as
/// `pert-ui-cpu::CpuRenderer` can serve captures directly without depending on
/// `pert-ui-runtime`.
///
/// # Invariants
///
/// Implementations must answer every job returned by [`Self::pending_captures`]
/// when passed to [`Self::complete_capture`], ignore jobs that are no longer
/// pending or belong to another host, and return `true` from
/// [`Self::complete_capture`] only when the job actually completed.
pub trait CaptureHost {
    /// Opaque handle for one admitted capture job.
    type Job;
    /// Host capture error type accepting renderer failures via
    /// [`CaptureRenderError`].
    type Error: From<CaptureRenderError>;

    /// Lists currently pending capture jobs awaiting rendered frames.
    fn pending_captures(&self) -> Vec<Self::Job>;

    /// Produces the display list to render for `job`.
    ///
    /// # Errors
    /// Returns the host's error when `job` is no longer pending or its scene
    /// cannot be painted.
    fn capture_scene(&mut self, job: &Self::Job) -> Result<DisplayList, Self::Error>;

    /// Delivers the rendered frame (or failure) for `job`. Returns `true` if
    /// `job` was pending and completed.
    fn complete_capture(&mut self, job: &Self::Job, frame: Result<FrameImage, Self::Error>)
    -> bool;
}
