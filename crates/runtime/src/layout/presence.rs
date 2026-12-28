//! Whether a component has anything to show in its parent's layout.

/// Whether a component has anything to show, for the parent that places it.
///
/// A component reports it with
/// [`Component::presence`](crate::Component::presence) and a container reads it
/// with [`MeasureContext::presence`](crate::MeasureContext::presence).
///
/// Most components are always [`Self::Shown`], also when they measure zero: a
/// canvas that takes whatever space it is given has no size of its own to
/// report. The other values come from components that only carry others.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Presence {
    /// Takes its place, with the gap or divider beside it.
    Shown,
    /// Carries nothing now, such as a column without children. A container
    /// leaves out its gap, but keeps an extent chosen for it, such as a
    /// sidebar's width while its list is empty.
    Empty,
    /// The application hid the content, as `View::visible_signal` and `Show` do.
    /// It takes no space in any container: the runtime measures it as nothing,
    /// without a minimum, and places it with an empty size and clip. A container
    /// that keeps an extent for it restores that when the content shows again.
    /// A popup or dialog that is hidden itself has no space either, so its
    /// owner is asked to close it with
    /// [`SurfaceDismissal::NoSpace`](crate::SurfaceDismissal::NoSpace).
    Hidden,
}
impl Presence {
    /// The presence of a group: shown if any of `items` is, hidden if all of them
    /// are, and otherwise empty, also without items.
    #[must_use]
    pub fn combined(items: &[Self]) -> Self {
        let (mut hidden, mut empty) = (false, false);
        for item in items {
            match *item {
                Self::Shown => return Self::Shown,
                Self::Hidden => hidden = true,
                Self::Empty => empty = true,
            }
        }
        if hidden && !empty {
            Self::Hidden
        } else {
            Self::Empty
        }
    }
}
