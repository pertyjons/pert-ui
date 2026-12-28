//! Components that wait for a time.

use super::Node;
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::{Rc, Weak},
    time::Duration,
};

/// The components of a window that wait for a time, earliest first. Each waits
/// for one time at most, which it keeps itself.
pub(super) struct Schedule {
    queue: RefCell<BTreeMap<(Duration, u64), Weak<Node>>>,
    due: fn(&Node) -> &Cell<Option<Duration>>,
}

impl Schedule {
    pub(super) fn new(due: fn(&Node) -> &Cell<Option<Duration>>) -> Self {
        Self {
            queue: RefCell::default(),
            due,
        }
    }
    /// Lets `node` wait for `time`, instead of what it waited for.
    pub(super) fn set(&self, node: &Rc<Node>, time: Duration) {
        self.clear(node);
        (self.due)(node).set(Some(time));
        self.queue
            .borrow_mut()
            .insert((time, node.serial), Rc::downgrade(node));
    }
    pub(super) fn clear(&self, node: &Node) {
        if let Some(time) = (self.due)(node).take() {
            self.queue.borrow_mut().remove(&(time, node.serial));
        }
    }
    pub(super) fn next(&self) -> Option<Duration> {
        let queue = self.queue.borrow();
        queue.first_key_value().map(|((time, _), _)| *time)
    }
    /// The next component whose time has come by `now`, which then no longer
    /// waits.
    pub(super) fn take_due(&self, now: Duration) -> Option<Rc<Node>> {
        while self.next()? <= now {
            let (_, node) = self.queue.borrow_mut().pop_first()?;
            if let Some(node) = node.upgrade() {
                (self.due)(&node).set(None);
                return Some(node);
            }
        }
        None
    }
    /// Every component that waits.
    pub(super) fn nodes(&self) -> Vec<Rc<Node>> {
        self.queue
            .borrow()
            .values()
            .filter_map(Weak::upgrade)
            .collect()
    }
}
