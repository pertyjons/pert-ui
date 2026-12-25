//! Shared GPU scene renderer implementation instantiated per supported `wgpu`
//! major version (`backend31` for `wgpu` 31 and `backend30` for `wgpu` 30).

pub(super) use super::{compat, wgpu};

pub(crate) mod external_textures;
pub(crate) mod geometry;
pub(crate) mod gradients;
pub(crate) mod layers;
pub(crate) mod pipelines;
pub(crate) mod retained;
pub(crate) mod scene_renderer;
pub(crate) mod shadows;
pub(crate) mod shapes;
pub(crate) mod strokes;
pub(crate) mod textures;
