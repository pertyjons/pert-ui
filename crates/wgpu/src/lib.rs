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

#[cfg(not(any(feature = "wgpu31", feature = "wgpu30")))]
compile_error!(
    "pert-ui-wgpu requires at least one GPU backend feature: enable `wgpu31` (default) or `wgpu30`"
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

mod error;
mod target;

#[cfg(feature = "wgpu31")]
#[path = "."]
mod backend31 {
    pub(crate) use ::wgpu;
    #[path = "wgpu_compat/v31.rs"]
    pub(crate) mod compat;
    #[path = "backend/mod.rs"]
    pub(crate) mod imp;
}

#[cfg(feature = "wgpu30")]
#[path = "."]
mod backend30 {
    pub(crate) use ::wgpu30 as wgpu;
    #[path = "wgpu_compat/v30.rs"]
    pub(crate) mod compat;
    #[cfg_attr(feature = "wgpu31", allow(clippy::duplicate_mod))]
    #[path = "backend/mod.rs"]
    pub(crate) mod imp;
}

#[cfg(feature = "surface")]
mod renderer;
#[cfg(all(test, feature = "wgpu31"))]
mod tests;
#[cfg(feature = "wgpu30")]
pub mod v30;
#[cfg(all(test, feature = "wgpu30"))]
mod v30_tests;

#[cfg(feature = "wgpu31")]
pub use backend31::imp::external_textures::ExternalTextureBinding;
#[cfg(feature = "wgpu31")]
pub use backend31::imp::pipelines::SceneShared;
#[cfg(feature = "wgpu31")]
pub use backend31::imp::scene_renderer::SceneRenderer;
pub use error::RenderError;
#[cfg(feature = "surface")]
pub use renderer::{Frame, Notice, Renderer};
pub use target::{EncodedFrame, TargetLoad, TargetSpec};

/// Presentation limits are shared with the CPU renderer and the facade, so
/// they are defined in `pert-ui-scene` and re-exported here unchanged.
pub use pert_ui_scene::{LimitError, ResourceKind};
