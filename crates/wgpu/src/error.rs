//! Why a frame could not be prepared or presented.

use pert_ui_scene::LimitError;

/// Failure in hardware setup, scene preparation, command submission or surface
/// recovery.
///
/// [`RenderError::Limit`], [`RenderError::Unconfigured`],
/// [`RenderError::NotPrepared`], and [`RenderError::Drawing`] (for example
/// [`pert_ui_scene::SceneError::UnresolvedExternalTexture`], which the host can
/// resolve by registering the texture and re-encoding) are fixable by the host
/// or its content and leave the renderer usable; the other variants report
/// missing capabilities or genuine GPU failures.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum RenderError {
    /// Scene-level drawing failure: vector fallback could not flatten or
    /// rasterize supplied geometry, a stroke could not be prepared (with the
    /// errors of [`pert_ui_scene::PreparedStroke::new`]), or a
    /// `DrawExternalTexture` command referenced an unregistered
    /// [`pert_ui_scene::ExternalTextureId`]
    /// ([`pert_ui_scene::SceneError::UnresolvedExternalTexture`]).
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
    /// or last resized to zero. A nonzero `Renderer::resize` configures it.
    #[error("the surface has no nonzero extent to render into")]
    Unconfigured,
    /// No scene is currently prepared for encoding:
    /// `SceneRenderer::prepare` or `SceneRenderer::prepare_arc` has
    /// not yet succeeded, or the most recent preparation failed.
    #[error("no prepared scene is available to encode")]
    NotPrepared,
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

impl From<pert_ui_scene::LayerPrepareError> for RenderError {
    /// Keeps the typed cause.
    fn from(error: pert_ui_scene::LayerPrepareError) -> Self {
        match error {
            pert_ui_scene::LayerPrepareError::Scene(error) => Self::Drawing(error),
            pert_ui_scene::LayerPrepareError::Limit(limit) => Self::Limit(limit),
            pert_ui_scene::LayerPrepareError::Shape(error) => Self::Shape(error),
            error => Self::Graphics(error.to_string()),
        }
    }
}
