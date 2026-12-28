//! Values the runtime owns that someone may observe.

use super::{ReadSignal, Signal, WeakSignal};
use crate::{RuntimeError, runtime::Shared};
use std::{
    cell::{Ref, RefCell},
    rc::Rc,
};

/// The observers of one value: a weakly held signal created on the first
/// request, so an unobserved value publishes nothing.
///
/// Equality and drop of the value's type must run no user code.
pub(crate) struct Observed<T>(RefCell<WeakSignal<T>>);

impl<T> Default for Observed<T> {
    fn default() -> Self {
        Self(RefCell::new(WeakSignal::default()))
    }
}

impl<T: PartialEq> Observed<T> {
    /// Returns the live signal, or creates one holding what `current` gives.
    pub(crate) fn read(
        &self,
        shared: &Rc<Shared>,
        current: impl FnOnce() -> T,
    ) -> Result<ReadSignal<T>, RuntimeError> {
        shared.readable()?;
        let mut weak = self.0.borrow_mut();
        let signal = weak.upgrade().unwrap_or_else(|| {
            let signal = Signal::new(shared.clone(), current());
            *weak = signal.downgrade();
            signal
        });
        Ok(signal.into())
    }
    /// Publishes what `current` gives to the observers, if any.
    pub(crate) fn publish(&self, current: impl FnOnce() -> T) {
        let signal = self.0.borrow().upgrade();
        if let Some(signal) = signal {
            signal.publish_trusted(current());
        }
    }
}

/// One presentation setting and its observers.
///
/// Equality and drop of the setting's type must run no user code.
#[derive(Default)]
pub(crate) struct Setting<T> {
    value: RefCell<T>,
    observed: Observed<T>,
}
impl<T: Clone + PartialEq> Setting<T> {
    pub(crate) fn get(&self) -> T {
        self.value.borrow().clone()
    }
    pub(crate) fn borrow(&self) -> Ref<'_, T> {
        self.value.borrow()
    }
    /// Stores and publishes `value`. Returns whether it changed.
    pub(crate) fn set(&self, value: T) -> bool {
        if *self.value.borrow() == value {
            return false;
        }
        self.value.replace(value);
        self.observed.publish(|| self.get());
        true
    }
    pub(crate) fn binding(&self, shared: &Rc<Shared>) -> Result<ReadSignal<T>, RuntimeError> {
        self.observed.read(shared, || self.get())
    }
}
