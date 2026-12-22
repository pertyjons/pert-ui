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

// TwoSum represents an edge as its rounded value and signed residual.
// Even f64 can lose a small width at a large f32 origin. Both parts
// are finite and compare lexicographically for finite f32 inputs.
fn edge(origin: f64, extent: f64) -> (f64, f64) {
    let sum = origin + extent;
    let added = sum - origin;
    (sum, (origin - (sum - added)) + (extent - added))
}

fn remaining(origin: f64, extent: f64, start: f64) -> f64 {
    let (end, residual) = edge(origin, extent);
    (end - start) + residual
}

/// Finite rectangle in logical pixels, with nonnegative width and height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect([f32; 4]);
impl Rect {
    /// Creates `[x, y, width, height]`; negative coordinates are permitted.
    ///
    /// # Errors
    /// Returns [`GeometryError::NonFinite`](crate::GeometryError::NonFinite) for
    /// non-finite data and [`GeometryError::Negative`](crate::GeometryError::Negative)
    /// for a negative size.
    pub fn new(x: f32, y: f32, width: f32, height: f32) -> Result<Self, crate::GeometryError> {
        let values = [x, y, width, height];
        if !values.iter().all(|v| v.is_finite()) {
            return Err(crate::GeometryError::NonFinite);
        }
        if width < 0.0 || height < 0.0 {
            return Err(crate::GeometryError::Negative);
        }
        Ok(Self(values))
    }
    /// The rectangle a validated size occupies at its own origin.
    ///
    /// This is the allocation a component paints into, so it is the usual argument
    /// to `Painter::fill_rect` and to `ArrangeContext::place`
    /// for a child that fills its parent. A [`Size`](crate::Size) is already finite
    /// and nonnegative, so no geometry can be rejected here.
    ///
    /// ```
    /// # use pert_ui_scene as pert_ui;
    /// # use pert_ui::{Rect, Size};
    /// let size = Size::new(80.0, 24.0)?;
    /// assert_eq!(Rect::from_size(size).values(), [0.0, 0.0, 80.0, 24.0]);
    /// # Ok::<(), pert_ui::GeometryError>(())
    /// ```
    #[must_use]
    pub const fn from_size(size: crate::Size) -> Self {
        Self([0.0, 0.0, size.width(), size.height()])
    }
    /// The rectangle a validated size occupies at a validated origin.
    ///
    /// A [`Point`](crate::Point) is finite and a [`Size`](crate::Size) is finite and
    /// nonnegative, so the result is always valid geometry; negative coordinates are
    /// permitted, as in [`Rect::new`].
    ///
    /// ```
    /// # use pert_ui_scene as pert_ui;
    /// # use pert_ui::{Point, Rect, Size};
    /// let rect = Rect::from_origin_size(Point::new(-4.0, 8.0)?, Size::new(80.0, 24.0)?);
    /// assert_eq!(rect.values(), [-4.0, 8.0, 80.0, 24.0]);
    /// # Ok::<(), pert_ui::GeometryError>(())
    /// ```
    #[must_use]
    pub const fn from_origin_size(origin: crate::Point, size: crate::Size) -> Self {
        Self([origin.x(), origin.y(), size.width(), size.height()])
    }
    /// The rectangle between two opposite corners, in any order.
    ///
    /// For a selection band or another rectangle dragged out from one point to
    /// another. Points on one line give a rectangle of zero width or height.
    ///
    /// # Errors
    /// [`GeometryError::NonFinite`](crate::GeometryError::NonFinite) when the
    /// corners lie farther apart than `f32` can represent.
    ///
    /// ```
    /// # use pert_ui_scene as pert_ui;
    /// # use pert_ui::{Point, Rect};
    /// let (press, now) = (Point::new(50.0, 10.0)?, Point::new(20.0, 30.0)?);
    /// assert_eq!(Rect::from_corners(press, now)?.values(), [20.0, 10.0, 30.0, 20.0]);
    /// # Ok::<(), pert_ui::GeometryError>(())
    /// ```
    pub fn from_corners(a: crate::Point, b: crate::Point) -> Result<Self, crate::GeometryError> {
        Self::new(
            a.x().min(b.x()),
            a.y().min(b.y()),
            (a.x() - b.x()).abs(),
            (a.y() - b.y()).abs(),
        )
    }
    /// Whether a point lies inside this rectangle.
    ///
    /// Containment is half-open on both axes: the left and top edges belong to the
    /// rectangle and the right and bottom edges do not, so adjacent rectangles
    /// tile a surface without a shared pixel column or row and without a gap. A
    /// zero-width or zero-height rectangle therefore contains nothing. The
    /// comparison is performed in double precision, so a far-off origin does not
    /// lose the extent to rounding.
    ///
    /// Both values must be in the same space. Pointer events carry logical window
    /// coordinates, while a component's retained geometry is usually local to its
    /// own allocation; convert the point with
    /// `EventContext::to_local` first.
    ///
    /// ```
    /// # use pert_ui_scene as pert_ui;
    /// # use pert_ui::{Point, Rect};
    /// let rect = Rect::new(10.0, 10.0, 20.0, 20.0)?;
    /// assert!(rect.contains(Point::new(10.0, 10.0)?));
    /// assert!(!rect.contains(Point::new(30.0, 20.0)?));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn contains(self, point: crate::Point) -> bool {
        let [x, y, width, height] = self.0.map(f64::from);
        let px = f64::from(point.x());
        let py = f64::from(point.y());
        px >= x && py >= y && px < x + width && py < y + height
    }
    /// Whether the rectangle covers no pixels.
    ///
    /// A zero-width or zero-height rectangle produces nothing when filled and
    /// hides everything it clips, so composition and backends can drop such work
    /// instead of encoding it. [`Rect::intersection`] returns zero area for
    /// disjoint rectangles, which makes this the test for "the clip removed it".
    ///
    /// ```
    /// # use pert_ui_scene as pert_ui;
    /// # use pert_ui::Rect;
    /// let visible = Rect::new(0.0, 0.0, 10.0, 10.0)?;
    /// assert!(!visible.is_empty());
    /// assert!(visible.intersection(Rect::new(20.0, 0.0, 10.0, 10.0)?).is_empty());
    /// # Ok::<(), pert_ui::SceneError>(())
    /// ```
    #[must_use]
    pub const fn is_empty(self) -> bool {
        let [_, _, width, height] = self.0;
        width <= 0.0 || height <= 0.0
    }
    /// The point halfway along both axes.
    ///
    /// The middle of finite geometry is finite: one that would lie beyond the
    /// range of `f32`, which needs both a position and an extent near
    /// [`f32::MAX`], is held at that limit.
    ///
    /// ```
    /// # use pert_ui_scene as pert_ui;
    /// # use pert_ui::{Point, Rect, Size};
    /// let rect = Rect::new(10.0, -4.0, 80.0, 24.0)?;
    /// assert_eq!(rect.center(), Point::new(50.0, 8.0)?);
    /// assert_eq!(Rect::from_size(Size::new(80.0, 24.0)?).center(), Point::new(40.0, 12.0)?);
    /// # Ok::<(), pert_ui::GeometryError>(())
    /// ```
    #[must_use]
    pub fn center(self) -> crate::Point {
        let [x, y, width, height] = self.0;
        crate::Point::trusted(
            (x + width / 2.0).min(f32::MAX),
            (y + height / 2.0).min(f32::MAX),
        )
    }
    /// This rectangle with every side moved `by` inwards, around the same
    /// [center](Self::center).
    ///
    /// An axis shorter than twice `by` has no room left: it gets zero extent
    /// at the center, so the result never reaches outside this rectangle and
    /// [`Self::is_empty`] tells that nothing remains.
    ///
    /// ```
    /// # use pert_ui_scene as pert_ui;
    /// # use pert_ui::Rect;
    /// let rect = Rect::new(10.0, 10.0, 40.0, 6.0)?;
    /// assert_eq!(rect.inset(2.into()).values(), [12.0, 12.0, 36.0, 2.0]);
    /// assert_eq!(rect.inset(5.into()).values(), [15.0, 13.0, 30.0, 0.0]);
    /// # Ok::<(), pert_ui::GeometryError>(())
    /// ```
    #[must_use]
    pub fn inset(self, by: crate::Length) -> Self {
        let [x, y, width, height] = self.0;
        let axis = |start: f32, extent: f32| {
            let by = by.get();
            if by >= extent - by {
                ((start + extent / 2.0).min(f32::MAX), 0.0)
            } else {
                ((start + by).min(f32::MAX), extent - 2.0 * by)
            }
        };
        let ((x, width), (y, height)) = (axis(x, width), axis(y, height));
        Self([x, y, width, height])
    }
    /// This rectangle moved by `x` and `y` logical pixels, its size unchanged.
    ///
    /// # Errors
    /// [`GeometryError::NonFinite`](crate::GeometryError::NonFinite) when a
    /// distance or the resulting position is NaN or infinite.
    ///
    /// ```
    /// # use pert_ui_scene as pert_ui;
    /// # use pert_ui::Rect;
    /// let rect = Rect::new(10.0, 10.0, 40.0, 6.0)?;
    /// assert_eq!(rect.offset(-12.0, 1.0)?.values(), [-2.0, 11.0, 40.0, 6.0]);
    /// # Ok::<(), pert_ui::GeometryError>(())
    /// ```
    pub fn offset(self, x: f32, y: f32) -> Result<Self, crate::GeometryError> {
        let [left, top, width, height] = self.0;
        Self::new(left + x, top + y, width, height)
    }
    /// The smallest rectangle that holds both rectangles.
    ///
    /// A rectangle without area still counts, with its position and any extent
    /// it has, so the union with one elsewhere reaches there. Start from the
    /// first rectangle of a collection rather than from an empty one at the
    /// origin.
    ///
    /// # Errors
    /// [`GeometryError::NonFinite`](crate::GeometryError::NonFinite) when the
    /// rectangles lie farther apart than `f32` can represent.
    ///
    /// ```
    /// # use pert_ui_scene as pert_ui;
    /// # use pert_ui::Rect;
    /// let nodes = [
    ///     Rect::new(10.0, 10.0, 20.0, 20.0)?,
    ///     Rect::new(50.0, 0.0, 10.0, 10.0)?,
    /// ];
    /// assert_eq!(nodes[0].union(nodes[1])?.values(), [10.0, 0.0, 50.0, 30.0]);
    /// # Ok::<(), pert_ui::GeometryError>(())
    /// ```
    pub fn union(self, other: Self) -> Result<Self, crate::GeometryError> {
        let [ax, ay, aw, ah] = self.0.map(f64::from);
        let [bx, by, bw, bh] = other.0.map(f64::from);
        let (x, y) = (ax.min(bx), ay.min(by));
        // An extent `f32` cannot hold exactly rounds up, so that neither
        // rectangle reaches outside the union.
        let cover = |extent: f64| {
            let rounded = extent as f32;
            if f64::from(rounded) < extent {
                rounded.next_up()
            } else {
                rounded
            }
        };
        Self::new(
            x as f32,
            y as f32,
            cover((ax + aw).max(bx + bw) - x),
            cover((ay + ah).max(by + bh) - y),
        )
    }
    /// Whether the rectangles overlap with positive area in logical pixels.
    /// Empty rectangles and rectangles touching only at an edge or corner
    /// never intersect. Use [`Self::intersection`] to obtain the overlap.
    #[must_use]
    pub fn intersects(self, other: Self) -> bool {
        !self.intersection(other).is_empty()
    }

    /// Whether all edges of `other` lie within or on this rectangle.
    /// Empty rectangles are tested at their actual position, so a zero-size
    /// rectangle at the bottom right is included even though [`Self::contains`]
    /// excludes a pointer on that boundary.
    ///
    /// ```
    /// # use pert_ui_scene as pert_ui;
    /// use pert_ui::Rect;
    /// let band = Rect::new(0.0, 0.0, 20.0, 20.0)?;
    /// let item = Rect::new(10.0, 5.0, 12.0, 8.0)?;
    /// assert!(band.intersects(item));
    /// assert!(!band.contains_rect(item));
    /// # Ok::<(), pert_ui::GeometryError>(())
    /// ```
    #[must_use]
    pub fn contains_rect(self, other: Self) -> bool {
        let [x, y, w, h] = self.0.map(f64::from);
        let [a, b, u, v] = other.0.map(f64::from);
        x <= a && y <= b && edge(a, u) <= edge(x, w) && edge(b, v) <= edge(y, h)
    }

    /// Intersects two logical rectangles; disjoint rectangles return zero area.
    #[must_use]
    pub fn intersection(self, other: Self) -> Self {
        let [ax, ay, aw, ah] = self.0.map(f64::from);
        let [bx, by, bw, bh] = other.0.map(f64::from);
        let x = ax.max(bx);
        let y = ay.max(by);
        Self([
            x as f32,
            y as f32,
            remaining(ax, aw, x).min(remaining(bx, bw, x)).max(0.0) as f32,
            remaining(ay, ah, y).min(remaining(by, bh, y)).max(0.0) as f32,
        ])
    }
    /// Horizontal position of the left edge in logical pixels; may be negative.
    ///
    /// ```
    /// # use pert_ui_scene as pert_ui;
    /// # use pert_ui::Rect;
    /// let rect = Rect::new(-4.0, 8.0, 80.0, 24.0)?;
    /// assert_eq!((rect.x(), rect.y()), (-4.0, 8.0));
    /// assert_eq!((rect.width(), rect.height()), (80.0, 24.0));
    /// # Ok::<(), pert_ui::SceneError>(())
    /// ```
    #[must_use]
    pub const fn x(self) -> f32 {
        self.0[0]
    }
    /// Vertical position of the top edge in logical pixels; may be negative.
    #[must_use]
    pub const fn y(self) -> f32 {
        self.0[1]
    }
    /// Finite, nonnegative width in logical pixels.
    #[must_use]
    pub const fn width(self) -> f32 {
        self.0[2]
    }
    /// Finite, nonnegative height in logical pixels.
    #[must_use]
    pub const fn height(self) -> f32 {
        self.0[3]
    }
    /// Returns `[x, y, width, height]` in logical pixels, for destructuring all
    /// four at once or uploading them to a backend.
    ///
    /// Read a single component through [`Rect::x`], [`Rect::y`], [`Rect::width`]
    /// or [`Rect::height`] instead of indexing this array, so the call site names
    /// what it reads.
    #[must_use]
    pub const fn values(self) -> [f32; 4] {
        self.0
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

#[cfg(test)]
mod tests;
