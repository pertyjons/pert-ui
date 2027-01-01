//! What a component draws with: the painter, shapes, paths and control chrome.

use crate::Color;

pub(crate) mod control_box;
pub(crate) mod error;
mod fills;
pub(crate) mod images;
pub(crate) mod origins;
pub(crate) mod painter;
pub(crate) mod paths;
mod scopes;
pub(crate) mod shapes;
pub(crate) mod text;

/// Crate-internal validated `const` color helper backed by [`Color::from_linear`].
pub(crate) const fn const_linear_rgb(red: f32, green: f32, blue: f32) -> Color {
    const_linear_rgba(red, green, blue, 1.0)
}

/// Crate-internal validated `const` RGBA color helper backed by [`Color::from_linear`].
pub(crate) const fn const_linear_rgba(red: f32, green: f32, blue: f32, alpha: f32) -> Color {
    match Color::from_linear(red, green, blue, alpha) {
        Ok(color) => color,
        Err(_) => panic!("invalid built-in linear color literal"),
    }
}

/// Crate-internal validated `const` opacity helper backed by [`crate::Opacity::new`].
pub(crate) const fn const_opacity(value: f32) -> crate::Opacity {
    match crate::Opacity::new(value) {
        Ok(opacity) => opacity,
        Err(_) => panic!("invalid built-in opacity literal"),
    }
}
