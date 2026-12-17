//! Validated geometric scalars and coordinates shared across scenes, layout,
//! input and renderers.

use crate::ViewScale;

/// Invalid coordinate, extent, scale or transform input.
///
/// ```
/// use pert_ui_scene::{GeometryError, Rect, Size, UiZoom};
///
/// assert_eq!(Size::new(-1.0, 4.0), Err(GeometryError::Negative));
/// assert_eq!(Rect::new(f32::NAN, 0.0, 1.0, 1.0), Err(GeometryError::NonFinite));
/// assert_eq!(
///     UiZoom::new(4.0).unwrap_err().to_string(),
///     "zoom factor is outside 0.75..=2"
/// );
/// ```
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum GeometryError {
    /// A coordinate, extent, matrix entry, factor, angle or computed result is
    /// NaN or infinite.
    #[error("geometry value is not finite")]
    NonFinite,
    /// A width, height, length or available extent is negative.
    #[error("extent is negative")]
    Negative,
    /// An extent that must be nonzero, such as a window size, is zero.
    #[error("extent is zero")]
    Empty,
    /// A minimum exceeds its maximum.
    #[error("minimum exceeds maximum")]
    InvertedBounds,
    /// A scale factor is zero or negative. An `AxisMapping` also rejects a
    /// subnormal scale here, whose reciprocal is not finite.
    #[error("scale must be positive")]
    NonPositiveScale,
    /// The matrix collapses the plane onto a line or a point, so it has no inverse.
    #[error("transform is not invertible")]
    Singular,
    /// A view scale lies outside [`ViewScale::MIN`]`..=`[`ViewScale::MAX`].
    #[error(
        "view scale is outside {}..={}",
        ViewScale::MIN.get(),
        ViewScale::MAX.get()
    )]
    ViewScaleOutOfRange,
    /// A UI zoom factor lies outside [`UiZoom::MIN`]`..=`[`UiZoom::MAX`].
    #[error(
        "zoom factor is outside {}..={}",
        UiZoom::MIN.get(),
        UiZoom::MAX.get()
    )]
    ZoomOutOfRange,
}

/// Finite nonnegative width and height in logical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    width: f32,
    height: f32,
}
impl From<[u16; 2]> for Size {
    /// Integer logical-pixel dimensions are always finite and nonnegative.
    fn from([width, height]: [u16; 2]) -> Self {
        Self {
            width: f32::from(width),
            height: f32::from(height),
        }
    }
}
impl Size {
    /// Zero extent on both axes.
    pub const ZERO: Self = Self {
        width: 0.0,
        height: 0.0,
    };
    /// Validates finite, nonnegative dimensions.
    ///
    /// # Errors
    /// [`GeometryError::NonFinite`] for NaN or an infinity and
    /// [`GeometryError::Negative`] for a negative dimension.
    pub fn new(width: f32, height: f32) -> Result<Self, GeometryError> {
        if !width.is_finite() || !height.is_finite() {
            return Err(GeometryError::NonFinite);
        }
        if width < 0.0 || height < 0.0 {
            return Err(GeometryError::Negative);
        }
        Ok(Self { width, height })
    }
    /// Width in logical pixels.
    #[must_use]
    pub const fn width(self) -> f32 {
        self.width
    }
    /// Height in logical pixels.
    #[must_use]
    pub const fn height(self) -> f32 {
        self.height
    }
}

/// Validated finite nonnegative extent in logical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Length(f32);
impl From<u16> for Length {
    fn from(value: u16) -> Self {
        Self(f32::from(value))
    }
}
impl Length {
    /// Zero logical-pixel extent.
    pub const ZERO: Self = Self(0.0);
    /// Creates an extent from an integer logical-pixel count.
    #[must_use]
    pub const fn from_u16(value: u16) -> Self {
        Self(value as f32)
    }
    /// Validates a logical extent, rejecting non-finite and negative input.
    ///
    /// # Errors
    /// [`GeometryError::NonFinite`] or [`GeometryError::Negative`].
    pub const fn new(value: f32) -> Result<Self, GeometryError> {
        if !value.is_finite() {
            return Err(GeometryError::NonFinite);
        }
        if value < 0.0 {
            return Err(GeometryError::Negative);
        }
        Ok(Self(value))
    }
    /// Logical-pixel value, before DPI/user scaling.
    #[must_use]
    pub const fn get(self) -> f32 {
        self.0
    }
    /// A constant the crate knows to be finite and nonnegative.
    pub(crate) const fn trusted(value: f32) -> Self {
        Self(value)
    }
}
impl TryFrom<f32> for Length {
    type Error = GeometryError;
    /// Validates like [`Length::new`].
    fn try_from(value: f32) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}
impl From<Length> for f32 {
    /// The extent in logical pixels, as [`Length::get`] returns it.
    fn from(length: Length) -> Self {
        length.0
    }
}

/// Finite logical coordinates or scroll displacement; negative values are allowed.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    x: f32,
    y: f32,
}
impl Point {
    /// The origin.
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };
    /// A constant the crate knows to be finite.
    pub(crate) const fn trusted(x: f32, y: f32) -> Self {
        Self { x, y }
    }
    /// Creates a point from integer logical coordinates.
    #[must_use]
    pub const fn from_i16(x: i16, y: i16) -> Self {
        Self {
            x: x as f32,
            y: y as f32,
        }
    }
    /// Creates a point from logical coordinates or a displacement.
    ///
    /// # Errors
    /// Returns [`GeometryError::NonFinite`] for a coordinate that is NaN or
    /// infinite; every finite value, negative included, is accepted.
    pub fn new(x: f32, y: f32) -> Result<Self, GeometryError> {
        if !x.is_finite() || !y.is_finite() {
            return Err(GeometryError::NonFinite);
        }
        Ok(Self { x, y })
    }
    /// Horizontal logical coordinate/displacement.
    #[must_use]
    pub const fn x(self) -> f32 {
        self.x
    }
    /// Vertical logical coordinate/displacement.
    #[must_use]
    pub const fn y(self) -> f32 {
        self.y
    }
    /// This point moved by `x` and `y` logical pixels.
    ///
    /// # Errors
    /// [`GeometryError::NonFinite`] when a distance or the resulting position
    /// is NaN or infinite.
    ///
    /// ```
    /// # use pert_ui_scene as pert_ui;
    /// # use pert_ui::Point;
    /// assert_eq!(Point::new(4.0, 8.0)?.offset(10.0, -8.0)?, Point::new(14.0, 0.0)?);
    /// # Ok::<(), pert_ui::GeometryError>(())
    /// ```
    pub fn offset(self, x: f32, y: f32) -> Result<Self, GeometryError> {
        Self::new(self.x + x, self.y + y)
    }
    /// The straight-line distance to `other` in logical pixels, such as how
    /// far a press has moved. Both points must be in the same space.
    ///
    /// The distance is finite: one beyond the range of `f32` is held at
    /// [`f32::MAX`].
    ///
    /// ```
    /// # use pert_ui_scene as pert_ui;
    /// # use pert_ui::Point;
    /// assert_eq!(Point::new(1.0, 1.0)?.distance(Point::new(4.0, 5.0)?), 5.0);
    /// # Ok::<(), pert_ui::GeometryError>(())
    /// ```
    #[must_use]
    pub fn distance(self, other: Self) -> f32 {
        (self.x - other.x).hypot(self.y - other.y).min(f32::MAX)
    }
}

/// Validated application zoom factor in `0.75..=2.0` (75–200%).
/// Default is 1.0. This affects all UI geometry and text; editor/world zoom is
/// independent. Values are preferences, not physical DPI or persisted identities.
///
/// # Serialization
///
/// With the `serde` feature a zoom is its factor, validated through
/// [`UiZoom::new`] when read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiZoom(f64);
// A validated zoom is finite, so equality is total.
impl Eq for UiZoom {}
impl PartialOrd for UiZoom {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for UiZoom {
    /// Numeric order. `total_cmp` agrees with `<` and `==` here, because
    /// a zoom is finite and at least `MIN`, so never NaN or zero.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.0.total_cmp(&other.0)
    }
}
impl std::hash::Hash for UiZoom {
    /// Hashes the bit pattern, which is unique per value because a zoom is
    /// finite and at least `MIN`, so never NaN or zero.
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.0.to_bits().hash(state);
    }
}
impl Default for UiZoom {
    fn default() -> Self {
        Self(1.0)
    }
}
impl UiZoom {
    /// The smallest zoom, 75%.
    pub const MIN: Self = Self(0.75);
    /// The largest zoom, 200%.
    pub const MAX: Self = Self(2.0);
    /// Validates a finite factor in `0.75..=2.0`; rejects invalid input without clamping.
    ///
    /// # Errors
    /// [`GeometryError::NonFinite`] for NaN or an infinity and
    /// [`GeometryError::ZoomOutOfRange`] outside [`Self::MIN`]`..=`[`Self::MAX`].
    pub fn new(factor: f64) -> Result<Self, GeometryError> {
        if !factor.is_finite() {
            return Err(GeometryError::NonFinite);
        }
        if !(Self::MIN.0..=Self::MAX.0).contains(&factor) {
            return Err(GeometryError::ZoomOutOfRange);
        }
        Ok(Self(factor))
    }
    /// Returns the user factor, before multiplying by the current screen DPI scale.
    #[must_use]
    pub const fn get(self) -> f64 {
        self.0
    }
    /// Next larger preset among 75, 90, 100, 110, 125, 150, 175, 200 percent.
    /// At the upper limit remains 200%; custom values advance to the next preset.
    #[must_use]
    pub fn increased(self) -> Self {
        Self(
            [0.75, 0.90, 1.0, 1.10, 1.25, 1.50, 1.75, 2.0]
                .into_iter()
                .find(|v| *v > self.0)
                .unwrap_or(2.0),
        )
    }
    /// Next smaller preset; at the lower limit remains 75%.
    #[must_use]
    pub fn decreased(self) -> Self {
        Self(
            [2.0, 1.75, 1.50, 1.25, 1.10, 1.0, 0.90, 0.75]
                .into_iter()
                .find(|v| *v < self.0)
                .unwrap_or(0.75),
        )
    }
}
impl TryFrom<f64> for UiZoom {
    type Error = GeometryError;
    /// Validates like [`UiZoom::new`].
    fn try_from(value: f64) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}
impl From<UiZoom> for f64 {
    fn from(value: UiZoom) -> Self {
        value.0
    }
}

// The serde representation; the public type documents it.
#[cfg(feature = "serde")]
mod serde_impls {
    use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};

    use super::UiZoom;

    impl Serialize for UiZoom {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            serializer.serialize_f64(self.0)
        }
    }

    impl<'de> Deserialize<'de> for UiZoom {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            Self::new(f64::deserialize(deserializer)?).map_err(D::Error::custom)
        }
    }
}
