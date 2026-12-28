//! Pixel rectangles as `[left, top, right, bottom]`, half open, and the raster
//! limits they must keep.

use super::{
    MAX_SIDE,
    error::{TextError, TextLimit},
};
use crate::MaskImage;

/// A rectangle of physical pixels.
pub(super) type Pixels = [i64; 4];

/// The smallest rectangle that holds both.
pub(super) fn union<T: Ord + Copy>(a: [T; 4], b: [T; 4]) -> [T; 4] {
    [
        a[0].min(b[0]),
        a[1].min(b[1]),
        a[2].max(b[2]),
        a[3].max(b[3]),
    ]
}

/// The part both have, or `None` when that has no area.
pub(super) fn intersect<T: Ord + Copy>(a: [T; 4], b: [T; 4]) -> Option<[T; 4]> {
    let common = [
        a[0].max(b[0]),
        a[1].max(b[1]),
        a[2].min(b[2]),
        a[3].min(b[3]),
    ];
    (common[0] < common[2] && common[1] < common[3]).then_some(common)
}

/// The smallest rectangle that holds all of `parts`, or `None` for none.
pub(super) fn enclosing<T: Ord + Copy>(parts: impl IntoIterator<Item = [T; 4]>) -> Option<[T; 4]> {
    parts.into_iter().reduce(union)
}

/// The width and height of a rectangle that one raster may cover.
///
/// # Errors
/// Returns [`TextError::TooLarge`] for a side or an area beyond the raster
/// limits.
pub(super) fn raster_size(bounds: Pixels) -> Result<[u32; 2], TextError> {
    let size = [bounds[2] - bounds[0], bounds[3] - bounds[1]];
    if size.iter().any(|side| *side > MAX_SIDE) {
        return Err(TextError::TooLarge(TextLimit::RasterSide));
    }
    if size[0] * size[1] > MaskImage::MAX_PIXELS as i64 {
        return Err(TextError::TooLarge(TextLimit::Coverage));
    }
    let side = |side: i64| u32::try_from(side).map_err(|_| TextError::Geometry);
    Ok([side(size[0])?, side(size[1])?])
}
