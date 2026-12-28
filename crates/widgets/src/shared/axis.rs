//! Geometry along and across one direction, written once for both.

use crate::{Constraints, CursorIcon, GeometryError, KeyCode, Orientation, Point, Rect, Size};

/// The direction a control or container works along: a row's width, a
/// column's height.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Axis {
    Horizontal,
    Vertical,
}

impl From<Orientation> for Axis {
    fn from(orientation: Orientation) -> Self {
        match orientation {
            Orientation::Horizontal => Self::Horizontal,
            Orientation::Vertical => Self::Vertical,
        }
    }
}

impl From<Axis> for Orientation {
    fn from(axis: Axis) -> Self {
        axis.order(Self::Horizontal, Self::Vertical).0
    }
}

impl Axis {
    /// Orders a value along the axis and one across it as (horizontal,
    /// vertical), or the other way around: the mapping is its own inverse.
    pub(crate) fn order<T>(self, along: T, across: T) -> (T, T) {
        match self {
            Self::Horizontal => (along, across),
            Self::Vertical => (across, along),
        }
    }
    /// The direction across this one.
    pub(crate) fn other(self) -> Self {
        self.order(Self::Vertical, Self::Horizontal).0
    }
    /// The extent of `size` along the axis.
    pub(crate) fn along(self, size: Size) -> f32 {
        self.order(size.width(), size.height()).0
    }
    /// The extent of `size` across the axis.
    pub(crate) fn across(self, size: Size) -> f32 {
        self.other().along(size)
    }
    /// The coordinate of `point` along the axis.
    pub(crate) fn coordinate(self, point: Point) -> f32 {
        self.order(point.x(), point.y()).0
    }
    /// The bound along the axis; `None` is unbounded.
    pub(crate) fn bound(self, constraints: Constraints) -> Option<f32> {
        self.order(constraints.width(), constraints.height()).0
    }
    /// A size from its extents along and across the axis.
    pub(crate) fn size(self, along: f32, across: f32) -> Result<Size, GeometryError> {
        let (width, height) = self.order(along, across);
        Size::new(width, height)
    }
    /// Constraints from their bounds along and across the axis.
    pub(crate) fn constraints(
        self,
        along: Option<f32>,
        across: Option<f32>,
    ) -> Result<Constraints, GeometryError> {
        let (width, height) = self.order(along, across);
        Constraints::new(width, height)
    }
    /// The rectangle at `start` with `extent`, each given along and across
    /// the axis.
    pub(crate) fn rect(self, start: (f32, f32), extent: (f32, f32)) -> Result<Rect, GeometryError> {
        let (x, y) = self.order(start.0, start.1);
        let (width, height) = self.order(extent.0, extent.1);
        Rect::new(x, y, width, height)
    }
    /// The start and extent of `area` along the axis.
    pub(crate) fn span(self, area: Rect) -> (f32, f32) {
        self.order((area.x(), area.width()), (area.y(), area.height()))
            .0
    }
    /// Whether an arrow key along the axis points forward, right or down;
    /// `None` for any other key.
    pub(crate) fn arrow(self, code: KeyCode) -> Option<bool> {
        let horizontal = (KeyCode::ArrowLeft, KeyCode::ArrowRight);
        let vertical = (KeyCode::ArrowUp, KeyCode::ArrowDown);
        let (backward, forward) = self.order(horizontal, vertical).0;
        (code == forward || code == backward).then_some(code == forward)
    }
    /// The cursor over something that is resized along the axis.
    pub(crate) fn resize_cursor(self) -> CursorIcon {
        self.order(CursorIcon::ResizeHorizontal, CursorIcon::ResizeVertical)
            .0
    }
}
