//! How a retained control takes over the fields of a new description.

use crate::shared::control_binding::{ValueBinding, same_binding};
use crate::{
    LiveItem, Parameter, ParameterValue, Permission, ReadSignal, SeriesSource, Signal, TextSource,
};
use std::{any::Any, cell::RefCell, rc::Rc};

/// Takes over a value of the new description, and returns whether it differs.
pub(crate) fn adopt<T: PartialEq>(mine: &mut T, next: T) -> bool {
    let changed = *mine != next;
    *mine = next;
    changed
}

/// Takes over a source of the new description, and returns whether it is
/// another one. The same source is kept, with what was read from it.
pub(crate) fn adopt_source<S: SameSource>(mine: &mut S, next: S) -> bool {
    let changed = !mine.is_same(&next);
    if changed {
        *mine = next;
    }
    changed
}

/// Something a control reads from, compared by identity and never by what it
/// reads now.
pub(crate) trait SameSource {
    fn is_same(&self, other: &Self) -> bool;
}
/// Whether a source behind another type is the same as `mine`.
pub(crate) fn is_same_any<S: SameSource + 'static>(mine: &S, other: &dyn Any) -> bool {
    other
        .downcast_ref::<S>()
        .is_some_and(|other| mine.is_same(other))
}
impl<S: SameSource> SameSource for Option<S> {
    fn is_same(&self, other: &Self) -> bool {
        match (self, other) {
            (Some(mine), Some(theirs)) => mine.is_same(theirs),
            (mine, theirs) => mine.is_none() && theirs.is_none(),
        }
    }
}
impl<T> SameSource for ReadSignal<T> {
    fn is_same(&self, other: &Self) -> bool {
        self.same_source(other)
    }
}
impl<T: 'static> SameSource for Signal<T> {
    fn is_same(&self, other: &Self) -> bool {
        self.read_only().same_source(&other.read_only())
    }
}
impl<T: ParameterValue> SameSource for Parameter<T> {
    fn is_same(&self, other: &Self) -> bool {
        self.snapshot().same_source(&other.snapshot())
    }
}
impl<T: LiveItem> SameSource for SeriesSource<T> {
    fn is_same(&self, other: &Self) -> bool {
        self.same_source(other)
    }
}
impl SameSource for TextSource {
    fn is_same(&self, other: &Self) -> bool {
        self.same_as(other)
    }
}
impl SameSource for Permission {
    fn is_same(&self, other: &Self) -> bool {
        self.same_as(other)
    }
}
impl<T> SameSource for Rc<RefCell<T>> {
    fn is_same(&self, other: &Self) -> bool {
        Self::ptr_eq(self, other)
    }
}
impl<T: 'static> SameSource for Rc<dyn ValueBinding<T>> {
    fn is_same(&self, other: &Self) -> bool {
        same_binding(self, other)
    }
}

#[cfg(test)]
mod tests;
