#![doc = include_str!("../README.md")]

mod blend;
mod frame;
mod gradients;
mod prepare;
mod renderer;
mod runs;
mod sampling;
mod srgb;

pub use renderer::{CpuRenderError, CpuRenderer, ExternalTextureResolver, ExternalTextureSnapshot};

#[cfg(test)]
mod tests;
