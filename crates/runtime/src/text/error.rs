//! Why text could not be prepared, and which limit it passed.

use super::{coverage::RASTER_BYTES, rich::RichText};

/// A bounded text request could not be prepared.
///
/// Text longer than
/// [`TextEditError::MAX_TEXT_BYTES`](crate::TextEditError::MAX_TEXT_BYTES) is
/// rejected before preparation with
/// [`TextEditError::TooLarge`](crate::TextEditError::TooLarge), the one error of
/// that limit.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum TextError {
    /// A configured or discovered font used during rasterization could not be read.
    #[error("font could not be read")]
    Font,
    /// No font is available for the requested text role.
    #[error("no font is available for the requested text role")]
    NoFont,
    /// Preparing the text would exceed the named limit.
    ///
    /// Font size is not limited here: text whose size times the effective scale
    /// (DPI scale, UI zoom and any view magnification) exceeds
    /// [`Self::MAX_FONT_PIXELS`] physical pixels is rasterized at that size and
    /// its coverage stretched, so it is softer but never rejected for its size
    /// alone. The other limits are not lowered that way: see [`TextLimit`].
    #[error("text preparation exceeds its limit of {0}")]
    TooLarge(TextLimit),
    /// Width/scale is invalid, font size is zero, or geometry is not finite.
    #[error("invalid text geometry")]
    Geometry,
    /// Font weight is non-finite or outside [`FontWeight::MIN`](crate::FontWeight::MIN)`..=`[`FontWeight::MAX`](crate::FontWeight::MAX).
    #[error("font weight must be finite and in 1..=1000")]
    InvalidWeight,
}
impl TextError {
    /// The largest font size, in physical pixels, that text and icons are
    /// rasterized at: 256.
    ///
    /// A larger size times effective scale is not an error. Preparation lowers
    /// the raster scale so the largest size in the text reaches exactly this
    /// value and the coverage is stretched where it is drawn, so the result is
    /// softer. [`TextLayout`](crate::TextLayout) records the scale it used.
    ///
    /// It lives on this error because it is a rendering cap, not an input
    /// limit: no variant reports it, and [`Self::TooLarge`] names it as the
    /// case that is not an error. It bounds icon rasterization as well as text.
    pub const MAX_FONT_PIXELS: u32 = 256;
}
/// A preparation limit that [`TextError::TooLarge`] names.
///
/// `Display` writes the limit with its value, such as `1024 rich-text segments`.
///
/// [`TextLimit::RasterSide`] and [`TextLimit::Coverage`] are measured in
/// physical pixels, on text laid out at the effective scale: the DPI scale times
/// the UI zoom times any view magnification. Unlike a font size above
/// [`TextError::MAX_FONT_PIXELS`], crossing them does not lower the scale, so
/// text that fits at 100% zoom or at a low DPI, such as a long unwrapped label,
/// can be rejected at a higher zoom or DPI. Wrap long text with a width, or keep
/// it short enough to fit at the largest zoom offered.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum TextLimit {
    /// More than [`RichText::MAX_SEGMENTS`] segments in one rich text.
    Segments,
    /// A prepared text wider or taller than [`Self::MAX_RASTER_SIDE`] physical
    /// pixels, including an inline gap wider than that.
    RasterSide,
    /// More than [`MaskImage::MAX_PIXELS`](crate::MaskImage::MAX_PIXELS) bytes (16 MiB) of coverage, or of the
    /// temporary glyph rasters read to compose it.
    Coverage,
}
impl TextLimit {
    /// The widest and tallest one prepared text may be, in physical pixels at
    /// its effective scale: 8192. Exceeding it is [`TextLimit::RasterSide`].
    ///
    /// It lives on this type because [`TextLimit::RasterSide`] is the one
    /// variant that reports it, for every path that prepares text.
    pub const MAX_RASTER_SIDE: u32 = 8192;
}
impl std::fmt::Display for TextLimit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Segments => write!(f, "{} rich-text segments", RichText::MAX_SEGMENTS),
            Self::RasterSide => write!(f, "{} physical pixels per side", Self::MAX_RASTER_SIDE),
            Self::Coverage => write!(f, "{} MiB of coverage", RASTER_BYTES / (1024 * 1024)),
        }
    }
}
