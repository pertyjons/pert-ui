//! Errors of starting or running a browser session.

/// Errors produced while starting or running a [`WebApp`](crate::WebApp).
#[derive(Clone, Debug, thiserror::Error)]
pub enum WebAppError {
    /// Browser window or performance clock is unavailable.
    #[error("browser environment unavailable: {0}")]
    Environment(String),
    /// Application initialization callback returned an error.
    #[error("application initialization failed: {0}")]
    Initialization(String),
    /// Runtime error while mounting, flushing, painting or delivering input.
    #[error(transparent)]
    Runtime(#[from] pert_ui::RuntimeError),
    /// Presentation backend failed to initialize, resize or render.
    #[error("renderer error: {0}")]
    Renderer(String),
    /// Viewport geometry was invalid.
    #[error("invalid viewport: {0}")]
    Viewport(String),
}
