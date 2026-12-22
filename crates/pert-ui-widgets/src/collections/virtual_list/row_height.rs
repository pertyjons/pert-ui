//! Fixed and themed row heights.

use crate::{MeasureContext, MetricRole};

/// The height of a collection's rows: a fixed number of logical pixels, or
/// a theme measurement the rows follow.
///
/// A plain number converts to [`Self::Fixed`] and a [`MetricRole`] to
/// [`Self::Metric`], so `VirtualList::new(items, 24.0)` keeps rows 24 pixels
/// tall in every density, while
/// `VirtualList::new(items, MetricRole::ControlHeight)` makes them as tall
/// as a control and lets them follow a density change. Rows that hold
/// controls or an editable cell need at least the control height.
///
/// A constructor validates a fixed height. A measurement is read at layout:
/// a theme that sets it to zero fails that layout with
/// [`GeometryError::Empty`](crate::GeometryError::Empty), and the rows keep
/// their last valid height. When the height changes, the row at the top of
/// the viewport stays there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RowHeight {
    /// This many logical pixels, whatever the density. It must be finite and
    /// positive.
    Fixed(f32),
    /// The current value of a theme measurement, read at layout, so a
    /// density or metrics change lays the rows out again. The measurement
    /// must be positive; a theme that sets it to zero fails the layout with
    /// [`GeometryError::Empty`](crate::GeometryError::Empty).
    Metric(MetricRole),
}
impl From<f32> for RowHeight {
    fn from(height: f32) -> Self {
        Self::Fixed(height)
    }
}
impl From<MetricRole> for RowHeight {
    fn from(role: MetricRole) -> Self {
        Self::Metric(role)
    }
}
impl RowHeight {
    /// The height before any layout: the fixed value, or the measurement's
    /// built-in Standard value until the theme is read.
    pub(crate) fn initial(self) -> f32 {
        match self {
            Self::Fixed(height) => height,
            Self::Metric(role) => crate::ThemeMetrics::default().metric(role),
        }
    }
    /// The height in the current theme, subscribing the layout to a
    /// measurement it follows.
    pub(crate) fn resolve(self, cx: &MeasureContext<'_>) -> f32 {
        match self {
            Self::Fixed(height) => height,
            Self::Metric(role) => cx.metric(role),
        }
    }
}
