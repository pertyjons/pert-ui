//! Controllers that one mounted component presents at a time.

use std::{
    cell::RefCell,
    rc::{Rc, Weak},
};

/// Identifies a component that can own a controller; its clones stand for the
/// same component.
#[derive(Clone, Debug, Default)]
pub(crate) struct OwnerToken(Rc<()>);

/// The component that owns a controller, as long as its token lives.
#[derive(Clone, Debug, Default)]
pub(crate) struct Owner(RefCell<Weak<()>>);

impl Owner {
    pub(crate) fn is(&self, token: &OwnerToken) -> bool {
        let owner = self.0.borrow().upgrade();
        owner.is_some_and(|owner| Rc::ptr_eq(&owner, &token.0))
    }
    pub(crate) fn exists(&self) -> bool {
        self.0.borrow().strong_count() > 0
    }
    /// Makes `token` the owner unless there is another one, and returns
    /// whether it owns the controller now.
    pub(crate) fn claim(&self, token: &OwnerToken) -> bool {
        if !self.exists() {
            self.0.replace(Rc::downgrade(&token.0));
        }
        self.is(token)
    }
    /// Gives the controller up.
    pub(crate) fn clear(&self) {
        self.0.take();
    }
    /// Takes over which component `other` is owned by.
    pub(crate) fn follow(&self, other: &Self) {
        let owner = other.0.borrow().clone();
        self.0.replace(owner);
    }
}
