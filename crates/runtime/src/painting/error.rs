//! Why drawing failed.

use crate::{GradientError, PathError, SceneError, StrokePrepareError};

/// Invalid drawing input or lifecycle use, the error of
/// [`Component::paint`](crate::Component::paint).
///
/// Drawing sits above [`RuntimeError`](crate::RuntimeError) and
/// [`SceneError`](crate::SceneError): every runtime failure during paint,
/// including invalid geometry and text preparation, is [`Self::Runtime`], and
/// `?` converts each leaf error such as [`GeometryError`](crate::GeometryError)
/// into that form. Scene-level failures (colors, images, vectors, gradients,
/// strokes and layer nesting) are carried transparently in [`Self::Scene`].
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::{DrawError, GeometryError, Rect, RuntimeError};
/// fn bar() -> Result<Rect, DrawError> {
///     Ok(Rect::new(0.0, 0.0, -1.0, 4.0)?)
/// }
/// assert_eq!(
///     bar(),
///     Err(DrawError::Runtime(RuntimeError::Geometry(GeometryError::Negative)))
/// );
/// ```
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum DrawError {
    /// Invalid scene data, missing resource reference, or vector/stroke/layer
    /// preparation failure.
    #[error(transparent)]
    Scene(SceneError),
    /// Invalid state-relative theme paint source.
    #[error(transparent)]
    ThemePaint(#[from] crate::ThemePaintError),
    /// Updates must be flushed before recording the scene.
    #[error("flush pending component updates before painting")]
    PendingUpdates,
    /// The UI runtime rejected the operation, geometry was invalid, or text could
    /// not be prepared.
    #[error(transparent)]
    Runtime(#[from] crate::RuntimeError),
}

impl From<SceneError> for DrawError {
    fn from(error: SceneError) -> Self {
        match error {
            SceneError::Geometry(error) => Self::Runtime(crate::RuntimeError::Geometry(error)),
            error => Self::Scene(error),
        }
    }
}

impl From<GradientError> for DrawError {
    fn from(error: GradientError) -> Self {
        Self::Scene(SceneError::Gradient(error))
    }
}

impl From<PathError> for DrawError {
    fn from(error: PathError) -> Self {
        Self::Scene(SceneError::Path(error))
    }
}

impl From<StrokePrepareError> for DrawError {
    fn from(error: StrokePrepareError) -> Self {
        Self::Scene(SceneError::Stroke(error))
    }
}
crate::error::leaf_conversions!(DrawError => DrawError::Runtime);
