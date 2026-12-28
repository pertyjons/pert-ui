//! Runtime-owned font shaping and retained coverage, without window/GPU services.

mod bounds;
mod cache;
mod coverage;
mod decorations;
mod discovery;
#[cfg(test)]
mod discovery_tests;
pub(crate) mod editor_session;
mod error;
mod faces;
mod fallback;
mod fit;
pub(crate) mod fonts;
mod format;
mod highlight;
mod icons;
pub(crate) mod input;
mod layout;
mod prepared;
mod raster;
pub(crate) mod selection;
pub(crate) mod source;
pub use discovery::{
    DiscoveredFamily, FallbackDiscovery, FontDiscovery, FontDiscoveryError, FontDiscoveryRequest,
};
pub use raster::tiles::{ParagraphDirection, ParagraphLayout};
mod registry;
mod repair;
mod resolve;
mod rich;
mod service;
mod shape;
mod style;
mod tabs;
pub use error::{TextError, TextLimit};
pub(crate) use fallback::UNFINISHED_SEARCH;
pub use fit::{FittedText, TextOverflow};
pub(crate) use fonts::FONT_ROLES;
pub use fonts::{FontData, FontError, FontFamilyId, FontId, FontRole, FontSource, IconGlyph};
pub use format::{FontStyle, FontWeight, TextFormat};
pub use highlight::HighlightError;
pub use icons::{Icon, IconSource};
pub use layout::TextLayout;
pub use rich::{RichText, TextColor, TextSpan};
#[cfg(test)]
pub(crate) use service::TextService;
pub(crate) use service::{TextCache, TextRequest};
pub use style::TextStyle;

/// [`TextLimit::MAX_RASTER_SIDE`] in the signed arithmetic of canvas bounds.
const MAX_SIDE: i64 = TextLimit::MAX_RASTER_SIDE as i64;
/// [`TextError::MAX_FONT_PIXELS`] in the floating-point arithmetic of scales.
pub(crate) const MAX_FONT_PIXELS: f64 = TextError::MAX_FONT_PIXELS as f64;

/// `scale`, lowered so the largest of `sizes` (logical pixels) is rasterized at
/// no more than [`MAX_FONT_PIXELS`]. The same sizes give the same scale, so
/// cache keys stay stable.
fn effective_scale(scale: f64, sizes: impl IntoIterator<Item = f32>) -> f64 {
    if !scale.is_finite() {
        return scale;
    }
    let largest = f64::from(sizes.into_iter().fold(0.0, f32::max));
    if largest > 0.0 && scale * largest > MAX_FONT_PIXELS {
        MAX_FONT_PIXELS / largest
    } else {
        scale
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod rich_tests;
