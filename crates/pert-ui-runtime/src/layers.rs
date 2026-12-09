//! Isolated layer primitives: group opacity and shaped clip silhouettes.
use crate::{GeometryError, Length, Rect, Shape, ShapeGeometry};
use std::hash::{Hash, Hasher};

/// Error returned when constructing an [`Opacity`] outside `0.0..=1.0`.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum OpacityError {
    /// The opacity was `NaN` or infinite.
    #[error("opacity must be finite")]
    NonFinite,
    /// The opacity was finite but outside `0.0..=1.0`.
    #[error("opacity must be within 0.0..=1.0")]
    OutOfRange,
}

/// Validated isolated group opacity in `0.0..=1.0`, with `-0.0` normalized to
/// `0.0`.
///
/// Applied uniformly to an entire isolated drawing group or component subtree
/// through [`Painter::with_opacity`](crate::Painter::with_opacity),
/// [`Component::opacity`](crate::Component::opacity), or
/// [`Container::opacity`](crate::Container::opacity): overlapping opaque
/// elements inside the group composite together first and fade once, rather
/// than double-blending through each other.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::{Opacity, OpacityError};
///
/// let half = Opacity::new(0.5)?;
/// assert_eq!(half.get(), 0.5);
/// assert!(!half.is_opaque());
/// assert!(!half.is_transparent());
/// assert_eq!(Opacity::new(-0.0)?, Opacity::TRANSPARENT);
/// assert_eq!(Opacity::new(1.5), Err(OpacityError::OutOfRange));
/// assert_eq!(Opacity::new(f32::NAN), Err(OpacityError::NonFinite));
/// # Ok::<(), OpacityError>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
#[must_use]
pub struct Opacity(f32);

impl Opacity {
    /// Fully opaque (`1.0`); introduces no offscreen layer on its own.
    pub const OPAQUE: Self = Self(1.0);
    /// Fully transparent (`0.0`); suppresses drawing of the group or subtree.
    pub const TRANSPARENT: Self = Self(0.0);

    /// Crate-internal validated constant constructor for built-in defaults.
    pub(crate) const fn const_unit(value: f32) -> Self {
        assert!(value >= 0.0 && value <= 1.0);
        Self(if value == 0.0 { 0.0 } else { value })
    }

    /// Validates an opacity value in `0.0..=1.0`, normalizing `-0.0` to `0.0`.
    ///
    /// # Errors
    /// Returns [`OpacityError::NonFinite`] for `NaN` or infinity and
    /// [`OpacityError::OutOfRange`] for finite values outside `0.0..=1.0`.
    pub fn new(value: f32) -> Result<Self, OpacityError> {
        if !value.is_finite() {
            return Err(OpacityError::NonFinite);
        }
        if !(0.0..=1.0).contains(&value) {
            return Err(OpacityError::OutOfRange);
        }
        Ok(Self(if value == 0.0 { 0.0 } else { value }))
    }

    /// Underlying factor in `0.0..=1.0`.
    #[must_use]
    pub const fn get(self) -> f32 {
        self.0
    }

    /// Whether this opacity is `1.0` (fully opaque).
    #[must_use]
    pub const fn is_opaque(self) -> bool {
        self.0 == 1.0
    }

    /// Whether this opacity is `0.0` (fully transparent).
    #[must_use]
    pub const fn is_transparent(self) -> bool {
        self.0 == 0.0
    }
}

impl Default for Opacity {
    /// Returns [`Opacity::OPAQUE`].
    fn default() -> Self {
        Self::OPAQUE
    }
}

impl Eq for Opacity {}

impl PartialOrd for Opacity {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Opacity {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.0.total_cmp(&other.0)
    }
}

impl Hash for Opacity {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.to_bits().hash(state);
    }
}

impl TryFrom<f32> for Opacity {
    type Error = OpacityError;
    /// Validates like [`Opacity::new`].
    fn try_from(value: f32) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl From<Opacity> for f32 {
    /// Returns the factor in `0.0..=1.0`, as [`Opacity::get`] does.
    fn from(value: Opacity) -> Self {
        value.0
    }
}

/// A shaped rectangular clip silhouette in logical pixels, with an optional
/// inward border inset.
///
/// Component-local when passed to
/// [`Painter::clip_children_shape`](crate::Painter::clip_children_shape) and
/// window-space when carried on
/// [`DrawCommand::PushLayer`](crate::DrawCommand::PushLayer). Prepared through
/// [`PreparedShape::new`](crate::PreparedShape::new) via
/// [`Self::as_geometry`] so clipped pixels match
/// [`DrawCommand::DrawShape`](crate::DrawCommand::DrawShape) outer and inner
/// borders at every scale and zoom.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::{LayerClip, Length, Rect, Shape, ShapeGeometry};
///
/// let rect = Rect::new(0.0, 0.0, 120.0, 80.0)?;
/// let shape = Shape::rounded(Length::from(10));
/// let clip = LayerClip::new(rect, shape).with_inset(Length::from(2));
/// assert_eq!(clip.rect(), rect);
/// assert_eq!(clip.shape(), shape);
/// assert_eq!(clip.inset(), Length::from(2));
/// assert!(matches!(clip.as_geometry(), ShapeGeometry::InsetRect { .. }));
/// # Ok::<(), pert_ui::GeometryError>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
#[must_use]
pub struct LayerClip {
    rect: Rect,
    shape: Shape,
    inset: Length,
}

impl LayerClip {
    /// Creates a shaped clip for `(rect, shape)` with zero inset.
    pub const fn new(rect: Rect, shape: Shape) -> Self {
        Self {
            rect,
            shape,
            inset: Length::ZERO,
        }
    }

    /// Replaces the inward border inset, clipping to the inner boundary of a
    /// border `inset` logical pixels wide on `(rect, shape)`.
    ///
    /// Prepared with [`ShapeGeometry::InsetRect`], whose snapped inset meets
    /// the inner edge of [`Painter::stroke_shape`](crate::Painter::stroke_shape)
    /// at every scale and zoom.
    pub const fn with_inset(mut self, inset: Length) -> Self {
        self.inset = inset;
        self
    }

    /// Unclipped silhouette bounds in logical pixels.
    #[must_use]
    pub const fn rect(self) -> Rect {
        self.rect
    }

    /// Corner silhouette (round, cut, or per-corner mixed).
    #[must_use]
    pub const fn shape(self) -> Shape {
        self.shape
    }

    /// Inward border inset in logical pixels (`0.0` when unset).
    #[must_use]
    pub const fn inset(self) -> Length {
        self.inset
    }

    /// Converts this clip silhouette into the [`ShapeGeometry`] passed to
    /// [`PreparedShape::new`](crate::PreparedShape::new).
    #[must_use]
    pub fn as_geometry(self) -> ShapeGeometry {
        if self.inset.get() > 0.0 {
            ShapeGeometry::InsetRect {
                rect: self.rect,
                shape: self.shape,
                inset: self.inset,
            }
        } else {
            ShapeGeometry::Rect {
                rect: self.rect,
                shape: self.shape,
            }
        }
    }

    pub(crate) fn is_trivial(self) -> bool {
        self.shape == Shape::RECTANGLE && self.inset.get() == 0.0
    }

    pub(crate) fn placed(
        self,
        origin: (f64, f64),
        view: f32,
    ) -> Result<Option<Self>, GeometryError> {
        let rect =
            crate::transform::map_rect(self.rect, origin, view).ok_or(GeometryError::NonFinite)?;
        if rect.is_empty() {
            return Ok(None);
        }
        let shape = self.shape.scaled(view)?;
        let inset = Length::new((f64::from(self.inset.get()) * f64::from(view)) as f32)?;
        Ok(Some(Self { rect, shape, inset }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn opacity_validates_normalizes_and_orders() {
        assert_eq!(Opacity::default(), Opacity::OPAQUE);
        assert_eq!(Opacity::OPAQUE.get(), 1.0);
        assert!(Opacity::OPAQUE.is_opaque());
        assert!(!Opacity::OPAQUE.is_transparent());
        assert!(Opacity::TRANSPARENT.is_transparent());
        assert!(!Opacity::TRANSPARENT.is_opaque());

        let neg_zero = Opacity::new(-0.0).unwrap();
        assert_eq!(neg_zero, Opacity::TRANSPARENT);
        assert_eq!(neg_zero.get().to_bits(), 0.0f32.to_bits());

        let half = Opacity::try_from(0.5).unwrap();
        assert_eq!(f32::from(half), 0.5);
        assert!(Opacity::TRANSPARENT < half);
        assert!(half < Opacity::OPAQUE);

        let mut set = HashSet::new();
        set.insert(Opacity::TRANSPARENT);
        set.insert(neg_zero);
        set.insert(half);
        assert_eq!(set.len(), 2);

        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(Opacity::new(bad), Err(OpacityError::NonFinite));
        }
        for bad in [-0.001, -1.0, 1.001, 2.0] {
            assert_eq!(Opacity::new(bad), Err(OpacityError::OutOfRange));
        }
    }

    #[test]
    fn layer_clip_converts_to_rect_or_inset_rect() {
        let rect = Rect::new(2.0, 4.0, 100.0, 50.0).unwrap();
        let shape = Shape::rounded(Length::from(8));
        let plain = LayerClip::new(rect, shape);
        assert_eq!(plain.as_geometry(), ShapeGeometry::Rect { rect, shape });
        let inset = plain.with_inset(Length::from(2));
        assert_eq!(
            inset.as_geometry(),
            ShapeGeometry::InsetRect {
                rect,
                shape,
                inset: Length::from(2),
            }
        );
        assert!(LayerClip::new(rect, Shape::RECTANGLE).is_trivial());
        assert!(!plain.is_trivial());
        assert!(
            !LayerClip::new(rect, Shape::RECTANGLE)
                .with_inset(Length::from(1))
                .is_trivial()
        );
    }
}
