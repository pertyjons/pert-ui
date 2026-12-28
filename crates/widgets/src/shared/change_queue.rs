//! Changes a component reports in the event phase, one per request.

use crate::Notifier;
use std::collections::VecDeque;

/// Changes not yet delivered, oldest first.
///
/// Every request to the runtime has a slot. A forgotten change leaves its slot
/// empty, so an earlier request cannot deliver a newer change ahead of what
/// other components changed in between.
#[derive(Debug)]
pub(crate) struct ChangeQueue<T> {
    slots: VecDeque<Option<T>>,
    notifier: Option<Notifier>,
}

impl<T> Default for ChangeQueue<T> {
    fn default() -> Self {
        Self {
            slots: VecDeque::new(),
            notifier: None,
        }
    }
}

impl<T> ChangeQueue<T> {
    /// Starts reporting, which the first update does when it has settled what
    /// the component starts from.
    pub(crate) fn connect(&mut self, notifier: impl FnOnce() -> Notifier) {
        self.notifier.get_or_insert_with(notifier);
    }
    /// Adds a change, or drops it before [`Self::connect`].
    pub(crate) fn record(&mut self, change: T) {
        self.push(Some(change));
    }
    /// Adds a change in the place of an undelivered one that is the `same`, or
    /// after the others.
    pub(crate) fn record_over(&mut self, change: T, same: impl Fn(&T) -> bool) {
        match self.slots.iter_mut().flatten().find(|queued| same(queued)) {
            Some(queued) => *queued = change,
            None => self.record(change),
        }
    }
    /// Requests a delivery that has no change to report, unless one is already
    /// on its way.
    pub(crate) fn request(&mut self) {
        if self.slots.is_empty() {
            self.push(None);
        }
    }
    fn push(&mut self, slot: Option<T>) {
        if let Some(notifier) = &self.notifier {
            self.slots.push_back(slot);
            notifier.request();
        }
    }
    /// Drops the changes, as when nobody listens any longer.
    pub(crate) fn forget(&mut self) {
        self.forget_if(|_| true);
    }
    /// Drops the changes that are `dropped`.
    pub(crate) fn forget_if(&mut self, dropped: impl Fn(&T) -> bool) {
        for slot in &mut self.slots {
            slot.take_if(|change| dropped(change));
        }
    }
    /// The change to report at a delivery.
    pub(crate) fn take(&mut self) -> Option<T> {
        self.slots.pop_front().flatten()
    }
}
