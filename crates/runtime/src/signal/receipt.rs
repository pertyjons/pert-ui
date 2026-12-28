//! The status a caller watches after a request.

use super::{ReadSignal, Signal};
use crate::runtime::Shared;
use std::rc::Rc;

/// The shared receipt contract's storage: a status that stays readable
/// after runtime shutdown, and that components observe as a [`ReadSignal`].
///
/// Component receipts keep their status here and expose `status()` from
/// [`Self::get`] and `status_binding()` from [`Self::binding`]. Store only
/// small status values whose equality and drop run no user code, so
/// publication cannot fail and may happen in any phase, including teardown;
/// after shutdown the binding reads [`RuntimeError::Closed`](crate::RuntimeError::Closed) while
/// [`Self::get`] keeps giving the last status.
pub struct ReceiptStatus<S>(Signal<S>);
impl<S: std::fmt::Debug> std::fmt::Debug for ReceiptStatus<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.with(|status| {
            f.debug_struct("ReceiptStatus")
                .field("status", status)
                .finish_non_exhaustive()
        })
    }
}
/// Handles are equal when they refer to the same receipt instance, as
/// [`Self::same`] tells, so a receipt can derive its equality.
impl<S> PartialEq for ReceiptStatus<S> {
    fn eq(&self, other: &Self) -> bool {
        self.same(other)
    }
}
impl<S> Eq for ReceiptStatus<S> {}
impl<S> Clone for ReceiptStatus<S> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}
impl<S> ReceiptStatus<S> {
    pub(crate) fn new(shared: Rc<Shared>, status: S) -> Self {
        Self(Signal::new(shared, status))
    }
    /// The status as a reactive binding, which reads [`RuntimeError::Closed`](crate::RuntimeError::Closed)
    /// after shutdown.
    #[must_use]
    pub fn binding(&self) -> ReadSignal<S> {
        self.0.read_only()
    }
    /// Whether two handles refer to the same receipt instance.
    #[must_use]
    pub fn same(&self, other: &Self) -> bool {
        self.0.same_source(&other.0)
    }
    /// Reads the status in place, which must not record a new one.
    pub(crate) fn with<R>(&self, read: impl FnOnce(&S) -> R) -> R {
        read(&self.0.inner.value.borrow())
    }
}
impl<S: Clone + PartialEq> ReceiptStatus<S> {
    /// Creates a new receipt status owned by the same runtime as `owner`.
    #[must_use]
    pub fn new_for<T>(owner: &Signal<T>, status: S) -> Self {
        Self::new(owner.inner.shared.clone(), status)
    }
    /// The status, readable even after runtime shutdown.
    #[must_use]
    pub fn get(&self) -> S {
        self.with(S::clone)
    }
    /// Records a new status and notifies the binding's readers. A status equal
    /// to the current one changes nothing.
    pub fn set(&self, status: S) {
        self.0.publish_trusted(status);
    }
}

/// Formats receipts by the status they read. Nothing is borrowed while it is
/// written, so the writer may finish the receipt.
macro_rules! show_status {
    ($($receipt:ident),+) => {$(
        #[doc = concat!("Shows the current status, as [`", stringify!($receipt), "::status`] reads it.")]
        impl std::fmt::Debug for $receipt {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.debug_struct(stringify!($receipt))
                    .field("status", &self.status())
                    .finish()
            }
        }
    )+};
}
pub(crate) use show_status;
