//! The gallery's pages, one module for each category of the page list as the
//! README's table names them. The shell and the helpers the pages
//! share stay in `crate::gallery`.
pub(crate) mod animation;
pub(crate) mod bench;
mod bitmap_font;
pub(crate) mod chips;
pub(crate) mod controls;
pub(crate) mod data;
pub(crate) mod gradients;
pub(crate) mod layout;
pub(crate) mod matrix;
pub(crate) mod properties;
pub(crate) mod shadow_editor;
pub(crate) mod start;
pub(crate) mod surfaces;
pub(crate) mod text;
pub(crate) mod tools;
pub(crate) mod tracker;
mod wave;
