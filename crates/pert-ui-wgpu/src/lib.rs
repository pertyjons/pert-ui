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

mod error;
mod geometry;
mod gradients;
mod layers;
mod pipelines;
mod renderer;
mod retained;
mod shadows;
mod shapes;
mod strokes;
#[cfg(test)]
mod tests;
mod textures;

pub use error::RenderError;
pub use renderer::{Frame, Notice, Renderer};

/// Presentation limits are shared with the CPU renderer and the facade, so
/// they are defined in `pert-ui-runtime` and re-exported here unchanged.
pub use pert_ui_scene::{LimitError, ResourceKind};
