//! Lists of what the runtime reaches but someone else owns.

use std::{
    cell::RefCell,
    rc::{Rc, Weak},
};

/// Registered values the list does not keep alive, in registration order.
///
/// What was dropped is forgotten when the list is added to or read as a whole.
/// Reading as a whole hands out owned references, so the caller may run code
/// that registers more, or that drops what it reads.
pub(crate) struct WeakList<T: ?Sized>(RefCell<Vec<Weak<T>>>);

impl<T: ?Sized> Default for WeakList<T> {
    fn default() -> Self {
        Self(RefCell::new(Vec::new()))
    }
}

impl<T: ?Sized> WeakList<T> {
    pub(crate) fn add(&self, value: Weak<T>) {
        let mut list = self.0.borrow_mut();
        list.retain(|weak| weak.strong_count() > 0);
        list.push(value);
    }
    /// Everything still alive.
    pub(crate) fn live(&self) -> Vec<Rc<T>> {
        let mut live = Vec::new();
        self.0.borrow_mut().retain(|weak| {
            let value = weak.upgrade();
            let alive = value.is_some();
            live.extend(value);
            alive
        });
        live
    }
    /// Whether `test` holds for something still alive. The list stays borrowed
    /// while `test` runs, so it must neither register nor release anything.
    pub(crate) fn any(&self, mut test: impl FnMut(&T) -> bool) -> bool {
        self.0
            .borrow()
            .iter()
            .filter_map(Weak::upgrade)
            .any(|value| test(&value))
    }
    /// Keeps only what `keep` holds for, which must neither register nor
    /// release anything.
    pub(crate) fn retain(&self, mut keep: impl FnMut(&T) -> bool) {
        self.0
            .borrow_mut()
            .retain(|weak| weak.upgrade().is_some_and(|value| keep(&value)));
    }
    /// Empties the list and hands out what was still alive.
    pub(crate) fn take(&self) -> Vec<Rc<T>> {
        let list = std::mem::take(&mut *self.0.borrow_mut());
        list.iter().filter_map(Weak::upgrade).collect()
    }
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.0.borrow().len()
    }
}
