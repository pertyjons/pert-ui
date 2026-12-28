//! Values the runtime owns that someone may observe.

use super::{ReadSignal, Signal, WeakSignal};
use crate::runtime::Shared;
use std::{cell::RefCell, rc::Rc};

/// One observable presentation setting: a weakly held signal created on the
/// first request, so an unobserved setting publishes nothing.
///
/// Equality and drop of the setting's type must run no user code.
pub(crate) struct Observed<T>(RefCell<WeakSignal<T>>);

impl<T> Default for Observed<T> {
    fn default() -> Self {
        Self(RefCell::new(WeakSignal::default()))
    }
}

impl<T: PartialEq> Observed<T> {
    /// Returns the live signal, or creates one holding what `current` gives.
    pub(crate) fn read(&self, shared: &Rc<Shared>, current: impl FnOnce() -> T) -> ReadSignal<T> {
        let mut weak = self.0.borrow_mut();
        let signal = weak.upgrade().unwrap_or_else(|| {
            let signal = Signal::new(shared.clone(), current());
            *weak = signal.downgrade();
            signal
        });
        signal.into()
    }
    /// Publishes a changed setting to its observers, if any.
    pub(crate) fn publish(&self, value: T) {
        let signal = self.0.borrow().upgrade();
        if let Some(signal) = signal {
            signal.publish_trusted(value);
        }
    }
}
