//! Where a control's value comes from.

use crate::shared::adopt::SameSource;
use crate::{ReadSignal, RuntimeError, UpdateContext};

/// Where a display control's value comes from: a value that applies when the
/// description is adopted, or a binding read in the control's update.
///
/// Reconciliation compares sources, never shown values: only two fixed sources
/// with equal values, or two handles of one binding, are the same.
pub(crate) enum ValueSource<T> {
    Fixed(T),
    Bound(ReadSignal<T>),
}
impl<T: Default> Default for ValueSource<T> {
    fn default() -> Self {
        Self::Fixed(T::default())
    }
}
/// Equal fixed values, or the same binding, show the same without reading
/// anything. A change of kind is never the same, even when the shown value is
/// equal.
impl<T: PartialEq> SameSource for ValueSource<T> {
    fn is_same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Fixed(mine), Self::Fixed(theirs)) => mine == theirs,
            (Self::Bound(mine), Self::Bound(theirs)) => mine.same_source(theirs),
            _ => false,
        }
    }
}
impl<T: Clone + PartialEq + 'static> ValueSource<T> {
    /// Takes over another description's source for `shown`, and returns
    /// whether it is another one. A fixed value shows at once; a binding is
    /// read at the next update.
    pub(crate) fn adopt(&mut self, next: Self, shown: &mut T) -> bool {
        if self.is_same(&next) {
            return false;
        }
        if let Self::Fixed(value) = &next {
            shown.clone_from(value);
        }
        *self = next;
        true
    }
    /// The current value; a binding is read with [`UpdateContext::read`].
    pub(crate) fn read(&self, cx: &mut UpdateContext) -> Result<T, RuntimeError> {
        match self {
            Self::Fixed(value) => Ok(value.clone()),
            Self::Bound(source) => cx.read(source),
        }
    }
    /// The current value; a binding is read with
    /// [`UpdateContext::read_paint`].
    pub(crate) fn read_paint(&self, cx: &mut UpdateContext) -> Result<T, RuntimeError> {
        match self {
            Self::Fixed(value) => Ok(value.clone()),
            Self::Bound(source) => cx.read_paint(source),
        }
    }
}
