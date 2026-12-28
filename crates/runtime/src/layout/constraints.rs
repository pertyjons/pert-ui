//! Sizes a parent offers, layout failures and axes.

use crate::{GeometryError, Rect, RuntimeError, Size};

/// Direction of a linear control, slot or line: a slider, a level meter, a
/// virtual list's scroll axis or a divider. Positions increase rightward or
/// upward.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Orientation {
    /// Along x; the default. A slider has its minimum on the left and a
    /// divider is a horizontal line.
    #[default]
    Horizontal,
    /// Along y. A slider has its minimum at the bottom and a divider is a
    /// vertical line.
    Vertical,
}

/// Invalid layout configuration or a violated custom-container contract.
///
/// Invalid sizes, points and rectangles are [`GeometryError`]s; this error is
/// about how a container distributes space and treats its children.
///
/// A key variant carries the key it rejects, so the error is `Clone` but not
/// `Copy`; the argument variants stay unit, because the caller holds the
/// weight or ratio it passed.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum LayoutError {
    /// A custom layout addressed a missing child or placed a child twice, or a
    /// line index is outside a `VirtualAxis`.
    #[error("invalid child placement")]
    InvalidChild,
    /// A described item's key is empty or whitespace-only. Keys identify
    /// children for reconciliation and persistence and must carry text.
    #[error("item key is blank")]
    BlankKey,
    /// A described item's human-readable label, such as a tab title, section
    /// title, property label or breadcrumb segment, is empty or whitespace-only.
    #[error("item label is blank")]
    BlankLabel,
    /// Two described items of one container share the key held here, so
    /// neither could be addressed or retained unambiguously.
    #[error("two items share the key `{0}`")]
    DuplicateKey(String),
    /// A described item uses the key held here, which the container reserves
    /// for a part it generates itself, such as an overflow menu.
    #[error("item key `{0}` is reserved")]
    ReservedKey(String),
    /// An operation addressed the key held here, which the container does not
    /// have, such as a tool window or column that was never described or has
    /// been removed.
    #[error("no item has the key `{0}`")]
    UnknownKey(String),
    /// An operation addressed a tool-window edge the layout does not offer:
    /// one set to hold nothing, or one nothing is described on and the
    /// layout did not set.
    #[error("edge is not available in this layout")]
    UnavailableEdge,
    /// A table was described without columns.
    #[error("a table needs at least one column")]
    NoColumns,
    /// A weight that shares out space, such as a weighted grid track or a flexible
    /// table column, is not finite and strictly positive.
    #[error("layout weight must be finite and positive")]
    InvalidWeight,
    /// A split ratio is not finite or lies outside `0..=1`.
    #[error("split ratio must be within 0..=1")]
    InvalidRatio,
    /// A grid was given no column tracks.
    #[error("grid needs at least one column track")]
    NoTracks,
    /// A grid child's column span cannot be placed: a grid of tracks takes
    /// no span above one, and an equal-column grid none wider than its
    /// column count. The fields name the child's key, its span and the
    /// columns the grid offers a span (one for a grid of tracks).
    #[error("grid child `{key}` spans {span} columns; the grid allows at most {columns}")]
    SpanTooWide {
        /// The key of the child whose span was refused.
        key: String,
        /// The child's column span.
        span: u16,
        /// The widest span the grid accepts.
        columns: u16,
    },
    /// A virtualized list was given zero lanes.
    #[error("a virtual axis needs at least one lane")]
    NoLanes,
}

/// Available measurement space in logical pixels, with an explicit unbounded
/// value on each axis.
///
/// By default, bounded extents are upper limits: a parent may still arrange the
/// child at the smaller width it reports. A parent that will stretch the child
/// horizontally to the offered width marks that with
/// [`Self::with_stretched_width`], so a child whose height depends on its
/// arranged width (such as a form field wrapping help below a narrow control)
/// can measure at the width it will receive.
///
/// This is available space, not permission to violate a child's intrinsic minimum.
/// A component may report a larger extent, which its container clips or scrolls.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Constraints {
    width: Option<f32>,
    height: Option<f32>,
    stretched_width: bool,
}

/// Hard outer size limits, independent of preferred measurement and allocation.
/// Default permits any finite nonnegative size. Unbounded axes use `None`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SizeLimits {
    minimum: Size,
    maximum: Constraints,
}
impl SizeLimits {
    /// Specifies a hard minimum with no upper bound.
    #[must_use]
    pub const fn at_least(minimum: Size) -> Self {
        Self {
            minimum,
            maximum: Constraints {
                width: None,
                height: None,
                stretched_width: false,
            },
        }
    }
    /// Specifies one fixed outer size: `size` is both the minimum and the
    /// maximum on each axis.
    ///
    /// Equal bounds cannot be inverted, so unlike [`SizeLimits::new`] this
    /// cannot fail, and a fixed-size component can return it from
    /// [`Component::size_limits`](crate::Component::size_limits) directly.
    /// A size in whole logical pixels is built infallibly with
    /// `Size::from([width, height])`; [`Size::new`] takes fractional values
    /// and fails on a negative or non-finite one.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{Constraints, Size, SizeLimits};
    /// let size = Size::from([260, 260]); // the infallible form
    /// let fixed = SizeLimits::exact(size);
    /// assert_eq!(fixed, SizeLimits::new(size, Constraints::bounded(size))?);
    /// assert_eq!(fixed.constrain(Size::from([400, 10])), size);
    /// assert_eq!(size, Size::new(260.0, 260.0)?);
    /// # Ok::<(), pert_ui::GeometryError>(())
    /// ```
    #[must_use]
    pub const fn exact(size: Size) -> Self {
        Self {
            minimum: size,
            maximum: Constraints::bounded(size),
        }
    }
    pub(crate) fn available(self, constraints: Constraints) -> Constraints {
        fn axis(value: Option<f32>, minimum: f32, maximum: Option<f32>) -> Option<f32> {
            match (value, maximum) {
                (Some(value), maximum) => Some(value.max(minimum).min(maximum.unwrap_or(f32::MAX))),
                (None, maximum) => maximum,
            }
        }
        let width = axis(constraints.width, self.minimum.width(), self.maximum.width);
        Constraints {
            width,
            height: axis(
                constraints.height,
                self.minimum.height(),
                self.maximum.height,
            ),
            stretched_width: constraints.stretched_width && width.is_some(),
        }
    }
    /// Validates that each finite upper bound is at least the corresponding minimum.
    ///
    /// # Errors
    /// [`GeometryError::InvertedBounds`] when a maximum is below its minimum.
    pub fn new(minimum: Size, maximum: Constraints) -> Result<Self, GeometryError> {
        if maximum.width().is_some_and(|v| v < minimum.width())
            || maximum.height().is_some_and(|v| v < minimum.height())
        {
            return Err(GeometryError::InvertedBounds);
        }
        Ok(Self {
            minimum,
            maximum: Constraints {
                width: maximum.width,
                height: maximum.height,
                stretched_width: false,
            },
        })
    }
    /// Smallest permitted logical outer size.
    #[must_use]
    pub const fn minimum(self) -> Size {
        self.minimum
    }
    /// Upper logical bounds; `None` means unbounded on that axis.
    #[must_use]
    pub const fn maximum(self) -> Constraints {
        self.maximum
    }
    /// Clamps a measured size into these limits, raising it to the minimum first.
    ///
    /// This is the last step of a container's own `measure`: a preferred or natural
    /// size is a request, while limits are hard. The minimum wins over a smaller
    /// maximum only for limits built outside [`SizeLimits::new`], which rejects that
    /// combination. Both extents stay finite and nonnegative, so the result is always
    /// a valid [`Size`].
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// # use pert_ui::{Constraints, Size, SizeLimits};
    /// let limits = SizeLimits::new(Size::new(40.0, 20.0)?, Constraints::new(Some(80.0), None)?)?;
    /// let size = limits.constrain(Size::new(120.0, 10.0)?);
    /// assert_eq!((size.width(), size.height()), (80.0, 20.0));
    /// # Ok::<(), pert_ui::GeometryError>(())
    /// ```
    #[must_use]
    pub fn constrain(self, size: Size) -> Size {
        let width = size
            .width()
            .max(self.minimum.width())
            .min(self.maximum.width.unwrap_or(f32::MAX));
        let height = size
            .height()
            .max(self.minimum.height())
            .min(self.maximum.height.unwrap_or(f32::MAX));
        Size::new(width, height).unwrap_or(Size::ZERO)
    }
}
impl Constraints {
    /// Creates available space, each extent in logical pixels; `None` means
    /// unbounded.
    ///
    /// # Errors
    /// [`GeometryError::NonFinite`] for NaN or an infinity (unbounded is `None`)
    /// and [`GeometryError::Negative`] for a negative extent.
    pub fn new(width: Option<f32>, height: Option<f32>) -> Result<Self, GeometryError> {
        let values = [width, height].into_iter().flatten();
        if values.clone().any(|v| !v.is_finite()) {
            return Err(GeometryError::NonFinite);
        }
        if values.into_iter().any(|v| v < 0.0) {
            return Err(GeometryError::Negative);
        }
        Ok(Self {
            width,
            height,
            stretched_width: false,
        })
    }
    /// Bounded available space from a validated size.
    #[must_use]
    pub const fn bounded(size: Size) -> Self {
        Self {
            width: Some(size.width()),
            height: Some(size.height()),
            stretched_width: false,
        }
    }
    /// Marks whether the parent will arrange the child at [`Self::width`]
    /// rather than at a narrower preferred width the child reports.
    ///
    /// Has no effect when [`Self::width`] is `None` (an unbounded axis cannot
    /// be stretched), so an unbounded constraint remains unstretched.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::Constraints;
    ///
    /// let stretched = Constraints::new(Some(320.0), None)?.with_stretched_width(true);
    /// assert_eq!(stretched.stretched_width(), Some(320.0));
    /// assert_eq!(Constraints::default().with_stretched_width(true).stretched_width(), None);
    /// # Ok::<(), pert_ui::GeometryError>(())
    /// ```
    #[must_use]
    pub const fn with_stretched_width(self, stretched: bool) -> Self {
        Self {
            stretched_width: stretched && self.width.is_some(),
            ..self
        }
    }
    /// Offered width in logical pixels when the parent will stretch the child
    /// horizontally to it, or `None` when the width is unbounded or is only an
    /// upper bound.
    #[must_use]
    pub const fn stretched_width(self) -> Option<f32> {
        if self.stretched_width {
            self.width
        } else {
            None
        }
    }
    /// The largest size with the proportions of `preferred` that exceeds neither
    /// it nor the available space, for content that keeps its aspect ratio such
    /// as an image. An unbounded axis limits nothing. Without room along an axis
    /// the size is empty.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{Constraints, Size};
    ///
    /// let picture = Size::new(400.0, 100.0)?;
    /// let narrow = Constraints::new(Some(200.0), None)?;
    /// assert_eq!(narrow.fit(picture), Size::new(200.0, 50.0)?);
    /// assert_eq!(Constraints::default().fit(picture), picture);
    /// let icon = Constraints::new(Some(15.0), None)?.fit(Size::new(100.0, 100.0)?);
    /// assert_eq!(icon, Size::new(15.0, 15.0)?);
    /// # Ok::<(), pert_ui::GeometryError>(())
    /// ```
    #[must_use]
    pub fn fit(self, preferred: Size) -> Size {
        let [width, height] = [preferred.width(), preferred.height()].map(f64::from);
        let limit = |available: Option<f32>, preferred: f64| {
            let available = available.map(f64::from);
            let exceeded = available.filter(|&available| preferred > available);
            exceeded.map_or(1.0, |available| available / preferred)
        };
        let scale = limit(self.width, width).min(limit(self.height, height));
        Size::new((width * scale) as f32, (height * scale) as f32).unwrap_or(Size::ZERO)
    }
    /// Available width in logical pixels; `None` is unbounded.
    #[must_use]
    pub const fn width(self) -> Option<f32> {
        self.width
    }
    /// Available height in logical pixels; `None` is unbounded.
    #[must_use]
    pub const fn height(self) -> Option<f32> {
        self.height
    }
}

// Rectangle from raw layout arithmetic, as a runtime error for layout callbacks.
// Containers that already hold a validated `Size`, and optionally a `Point`, use
// `Rect::from_size`/`Rect::from_origin_size` and need no conversion.
pub(crate) fn rect(x: f32, y: f32, width: f32, height: f32) -> Result<Rect, RuntimeError> {
    Ok(Rect::new(x, y, width, height)?)
}
