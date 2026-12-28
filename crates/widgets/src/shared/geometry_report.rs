//! Reporting committed geometry changes from the event phase.

use crate::{ChangeOrigin, EventContext, Notifier, RuntimeError};
use std::cell::{Cell, RefCell};

type Handler<T> = Box<dyn FnMut(&mut EventContext, T, ChangeOrigin) -> Result<(), RuntimeError>>;

/// Tracks one committed geometry value a component reports to an application
/// callback: the callback, the value last reported, the origin of a change not yet
/// delivered and the notifier that schedules its delivery.
///
/// A component records each change with its origin from any phase, including
/// arrangement; the first record of a flush asks for one
/// [`Component::deliver_notifications`](crate::Component::deliver_notifications)
/// call, in which [`Self::deliver`] reports the current value and the last
/// origin once, unless the value equals the one last reported. Nothing is
/// recorded without a callback. Interior mutability lets `arrange` and other
/// `&self` paths record.
pub(crate) struct GeometryReport<T> {
    handler: Option<Handler<T>>,
    reported: RefCell<T>,
    pending: Cell<Option<ChangeOrigin>>,
    requested: Cell<bool>,
    notifier: RefCell<Option<Notifier>>,
}

impl<T: Clone + PartialEq> GeometryReport<T> {
    /// Starts with `initial` as the value already known to the application.
    pub(crate) fn new(initial: T) -> Self {
        Self {
            handler: None,
            reported: RefCell::new(initial),
            pending: Cell::new(None),
            requested: Cell::new(false),
            notifier: RefCell::new(None),
        }
    }
    /// Reports to `handler` from now on.
    pub(crate) fn report_to(
        &mut self,
        handler: impl FnMut(&mut EventContext, T, ChangeOrigin) -> Result<(), RuntimeError> + 'static,
    ) {
        self.handler = Some(Box::new(handler));
    }
    /// Takes over a new description's callback. A callback that starts, or a
    /// description without one, takes `current` as known.
    pub(crate) fn reconcile(&mut self, next: Self, current: T) {
        if next.handler.is_none() || self.handler.is_none() {
            self.know(current);
        }
        self.handler = next.handler;
    }
    /// Keeps the component's notifier, obtained in its update or an event,
    /// and asks for a delivery a change recorded before it had one needs.
    pub(crate) fn set_notifier(&self, notifier: impl FnOnce() -> Notifier) {
        if self.notifier.borrow().is_none() {
            self.notifier.replace(Some(notifier()));
        }
        if self.pending.get().is_some() {
            self.request();
        }
    }
    /// Records a change with its origin, replacing the origin of an earlier
    /// change in the same flush.
    pub(crate) fn record(&self, origin: ChangeOrigin) {
        if self.handler.is_none() {
            return;
        }
        self.pending.set(Some(origin));
        self.request();
    }
    /// Records a change only when no other change waits, for an adjustment
    /// such as clamping that completes a change already recorded.
    pub(crate) fn record_if_idle(&self, origin: ChangeOrigin) {
        if self.pending.get().is_none() {
            self.record(origin);
        }
    }
    fn request(&self) {
        if self.requested.get() {
            return;
        }
        if let Some(notifier) = self.notifier.borrow().as_ref() {
            notifier.request();
            self.requested.set(true);
        }
    }
    /// Reports a recorded change of the value to `current`. Whether it is
    /// reported, unchanged or refused by the callback, `current` becomes the
    /// value last reported, so nothing is replayed.
    pub(crate) fn deliver(
        &mut self,
        cx: &mut EventContext,
        current: T,
    ) -> Result<(), RuntimeError> {
        self.requested.set(false);
        let Some(origin) = self.pending.take() else {
            return Ok(());
        };
        if self.reported.replace(current.clone()) != current
            && let Some(handler) = &mut self.handler
        {
            handler(cx, current, origin)?;
        }
        Ok(())
    }
    /// Takes `current` as known to the application and forgets a change not
    /// yet delivered.
    pub(crate) fn know(&self, current: T) {
        self.pending.set(None);
        self.reported.replace(current);
    }
}
