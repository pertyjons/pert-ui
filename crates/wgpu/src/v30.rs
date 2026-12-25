//! Embedded, surface-free GPU scene renderer compiled against `wgpu` 30.
//!
//! Enable the optional `wgpu30` feature on `pert-ui-wgpu` when your host owns a
//! `wgpu` 30 `Device`, `Queue`, `CommandEncoder`, and `TextureView`:
//!
//! ```toml
//! [dependencies]
//! pert-ui-wgpu = { version = "...", default-features = false, features = ["wgpu30"] }
//! ```
//!
//! Because this module is additive, `wgpu30` also compiles cleanly alongside
//! the default `wgpu` 31 features (`wgpu31` and `surface`) when Cargo unifies
//! features across a workspace. Backend-version-independent types
//! ([`EncodedFrame`], [`LimitError`], [`RenderError`], [`ResourceKind`],
//! [`TargetLoad`], and [`TargetSpec`]) are re-exported here as aliases of the
//! crate-root types for ergonomic `use pert_ui_wgpu::v30::*;` imports.
//!
//! Surface ownership (`Renderer`, `Frame`, `Notice`) is not provided on `wgpu`
//! 30; hosts using `v30` supply their own `wgpu` 30 device, queue, and target
//! views.

pub use crate::backend30::imp::external_textures::ExternalTextureBinding;
pub use crate::backend30::imp::pipelines::SceneShared;
pub use crate::backend30::imp::scene_renderer::SceneRenderer;
pub use crate::{EncodedFrame, LimitError, RenderError, ResourceKind, TargetLoad, TargetSpec};
