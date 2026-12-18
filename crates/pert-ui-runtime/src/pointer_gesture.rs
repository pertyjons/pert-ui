//! Distinguishing a click from movement during a captured press.
use crate::{DRAG_THRESHOLD, Point};

/// Result of feeding a move to [`DragTracker::advance`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DragStep {
    /// Still below the drag threshold. A release can be a click.
    Pending,
    /// The first move reaching the threshold. Start the preview on this move.
    Started,
    /// A later move, including a return to the press or a layout refresh.
    Dragging,
}

/// Tracks the start of a drag within one component in logical window pixels.
///
/// Construct one per accepted press, using [`PointerEvent::position`](crate::PointerEvent::position).
/// Keep the content anchor separately, since layout, scrolling and zoom can
/// change how a window position maps into the document. Reset a [`ClickCounter`](crate::ClickCounter)
/// on [`DragStep::Started`]. Update a preview only if its result changed, as
/// the runtime can repeat a move after layout.
///
/// The component owns pointer capture and the initiating button. On its matching
/// release, use [`Self::is_dragging`] to choose between a drag and a click.
/// Discard the tracker on release, Escape, capture loss or input reset.
/// This helper never captures, schedules work or commits an edit.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::component::{DragStep, DragTracker, Point};
/// let mut drag = DragTracker::new(Point::ZERO);
/// assert_eq!(drag.advance(Point::from_i16(1, 0)), DragStep::Pending);
/// assert_eq!(drag.advance(Point::from_i16(6, 0)), DragStep::Started);
/// assert_eq!(drag.advance(Point::ZERO), DragStep::Dragging);
/// assert!(drag.is_dragging());
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DragTracker {
    origin: Point,
    dragging: bool,
}

impl DragTracker {
    /// Arms a fresh tracker at the press position in logical window pixels.
    #[must_use]
    pub const fn new(origin: Point) -> Self {
        Self {
            origin,
            dragging: false,
        }
    }

    /// The original window position, unchanged throughout the gesture.
    #[must_use]
    pub const fn origin(self) -> Point {
        self.origin
    }

    /// Whether any move reached [`DRAG_THRESHOLD`] since the press.
    #[must_use]
    pub const fn is_dragging(self) -> bool {
        self.dragging
    }

    /// Classifies a move by its straight-line distance from the press in
    /// logical window pixels. Equality with [`DRAG_THRESHOLD`] starts a drag.
    #[must_use]
    pub fn advance(&mut self, position: Point) -> DragStep {
        if self.dragging {
            DragStep::Dragging
        } else if position.distance(self.origin) < DRAG_THRESHOLD {
            DragStep::Pending
        } else {
            self.dragging = true;
            DragStep::Started
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threshold_is_radial_inclusive_and_latched() {
        let start = Point::from_i16(-1, 12);
        let mut drag = DragTracker::new(start);
        let half = DRAG_THRESHOLD / 2.0;
        for dx in [-half, half, -half] {
            assert_eq!(
                drag.advance(start.offset(dx, half).unwrap()),
                DragStep::Pending
            );
        }
        assert!(!drag.is_dragging());
        let edge = start.offset(0.0, DRAG_THRESHOLD).unwrap();
        assert_eq!(drag.advance(edge), DragStep::Started);
        assert_eq!(drag.advance(edge), DragStep::Dragging);
        assert_eq!(drag.advance(start), DragStep::Dragging);
        assert_eq!(drag.origin(), start);
        assert!(drag.is_dragging());
        assert_eq!(
            DragTracker::new(start).advance(start.offset(half * 1.5, half * 1.5).unwrap()),
            DragStep::Started
        );
    }
}
