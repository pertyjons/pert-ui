//! An application callback that may be replaced while it runs.

use crate::{Color, EventContext, RuntimeError};
use std::cell::RefCell;

/// The report of a color a user write committed, for a picker's slot, which
/// the popover holding the picker shares so that a new description reaches it.
pub(crate) type ColorHandler = dyn FnMut(&mut EventContext, Color) -> Result<(), RuntimeError>;

/// The callback a component or controller reports through, at most one.
///
/// It is taken out for the call, so no borrow spans application code: the
/// callback may call back in, and describe or remove itself. Shared through
/// an `Rc`, it follows redescription in every place that reports through it.
pub(crate) struct HandlerSlot<F: ?Sized>(RefCell<Slot<F>>);

enum Slot<F: ?Sized> {
    Empty,
    Ready(Box<F>),
    /// The callback is out for its call. One that finds anything else here
    /// afterwards was replaced or removed, and is not put back.
    Running,
}
impl<F: ?Sized> Default for HandlerSlot<F> {
    fn default() -> Self {
        Self(RefCell::new(Slot::Empty))
    }
}
impl<F: ?Sized> HandlerSlot<F> {
    pub(crate) fn new(handler: Box<F>) -> Self {
        Self(RefCell::new(Slot::Ready(handler)))
    }
    /// Installs `handler`, or removes the one there.
    pub(crate) fn set(&self, handler: Option<Box<F>>) {
        self.0.replace(handler.map_or(Slot::Empty, Slot::Ready));
    }
    /// Takes over what a new description installs, or removes the callback
    /// when it installs none.
    pub(crate) fn adopt(&self, next: &Self) {
        let next = next.0.replace(Slot::Empty);
        self.0.replace(next);
    }
    /// Whether a callback is installed, also while it runs.
    pub(crate) fn is_installed(&self) -> bool {
        !matches!(*self.0.borrow(), Slot::Empty)
    }
    /// Runs the callback, if there is one that is not running already.
    pub(crate) fn call(
        &self,
        run: impl FnOnce(&mut F) -> Result<(), RuntimeError>,
    ) -> Result<(), RuntimeError> {
        self.try_call(run).unwrap_or(Ok(()))
    }
    /// Runs the callback, or returns `None` without one or while it runs
    /// already. It is put back afterwards, also after an error, unless it was
    /// replaced or removed meanwhile.
    pub(crate) fn try_call<R>(&self, run: impl FnOnce(&mut F) -> R) -> Option<R> {
        let mut slot = self.0.borrow_mut();
        if !matches!(*slot, Slot::Ready(_)) {
            return None;
        }
        let Slot::Ready(mut handler) = std::mem::replace(&mut *slot, Slot::Running) else {
            return None;
        };
        drop(slot);
        let result = run(&mut handler);
        let mut slot = self.0.borrow_mut();
        if matches!(*slot, Slot::Running) {
            *slot = Slot::Ready(handler);
        }
        Some(result)
    }
}
