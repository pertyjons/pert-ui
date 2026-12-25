//! Where a dragged row lands and how that is shown.

use crate::ListDropPosition;

/// The pointer over a [reorderable](crate::VirtualList::reorderable) list during a
/// drag, as a [placement rule](crate::VirtualList::placement) sees it.
///
/// It names the item under the pointer twice: by its position in the rows the
/// list shows, which is where a mark is drawn, and by its key. The
/// application's model may have changed since those rows were built, so a rule
/// resolves the key against its own model to decide the position and marks by
/// the shown position.
#[derive(Clone, Debug, PartialEq)]
pub struct ListDropPoint {
    pub(crate) index: Option<usize>,
    pub(crate) key: Option<String>,
    pub(crate) fraction: f32,
    pub(crate) across: f32,
}

impl ListDropPoint {
    /// The shown position of the item under the pointer, clamped into the
    /// list: the last item past the end, and `None` only in an empty list.
    #[must_use]
    pub const fn index(&self) -> Option<usize> {
        self.index
    }
    /// The key of that item in the rows the list shows; `None` in an empty
    /// list.
    #[must_use]
    pub fn key(&self) -> Option<&str> {
        self.key.as_deref()
    }
    /// How far along that item the pointer is, along the scrolling axis: from
    /// 0 at its start to 1 at its end, and 1 past the last item.
    #[must_use]
    pub const fn fraction(&self) -> f32 {
        self.fraction
    }
    /// The pointer's position across the scrolling axis, in the list's local
    /// logical pixels: x in a vertical list, y in a horizontal one. It may lie
    /// outside the list while a drag rests beside it.
    #[must_use]
    pub const fn across(&self) -> f32 {
        self.across
    }
}

/// Where a drop goes and how the list shows it, as a
/// [placement rule](crate::VirtualList::placement) answers.
#[derive(Clone, Debug, PartialEq)]
pub struct ListDropPlacement {
    pub(crate) position: ListDropPosition,
    pub(crate) mark: ListDropMark,
}

impl ListDropPlacement {
    /// A drop at `position`, shown with `mark`.
    #[must_use]
    pub const fn new(position: ListDropPosition, mark: ListDropMark) -> Self {
        Self { position, mark }
    }
    /// Where the drop goes; the reorder callback receives it in its
    /// [`ListDrop`](crate::ListDrop).
    #[must_use]
    pub const fn position(&self) -> &ListDropPosition {
        &self.position
    }
    /// How the list shows it.
    #[must_use]
    pub const fn mark(&self) -> ListDropMark {
        self.mark
    }
}

/// The indication a list draws for a drop over it, by shown position.
///
/// Positions are the rows the list shows, as [`ListDropPoint::index`] reports
/// them. A boundary past the last item draws at the list's end, and an item
/// outside the viewport draws nothing visible, so a stale mark cannot fail.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ListDropMark {
    /// A Primary insertion line at an item boundary.
    Line {
        /// The boundary before the item at this position; the item count is
        /// the boundary after the last item.
        boundary: usize,
        /// Logical pixels the line starts into the lane, for nesting such as
        /// a tree's levels. Only a single-lane vertical list indents; zero,
        /// negative and NaN draw the full lane, and the indent never exceeds
        /// it.
        indent: f32,
    },
    /// The item at this position is outlined: the drop goes into it.
    Into(usize),
}
