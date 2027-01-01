//! Walks from a component to its root, on screen and by ownership.

use super::{Entry, Node, Runtime, WidgetId};
use std::rc::Rc;

impl Node {
    /// The component this one is presented in. A detached view is the root of its
    /// own window.
    pub(super) fn presentation_parent(&self) -> Option<Rc<Self>> {
        if self.detached.get() {
            None
        } else {
            self.logical_parent()
        }
    }
    pub(super) fn presentation_parent_serial(&self) -> Option<u64> {
        if self.detached.get() {
            None
        } else {
            self.logical_parent_serial()
        }
    }
    /// This component and those it is presented in, nearest first.
    pub(super) fn presentation_path(self: &Rc<Self>) -> impl Iterator<Item = Rc<Self>> + use<> {
        std::iter::successors(Some(self.clone()), |node| node.presentation_parent())
    }
    /// The components this one is presented in, nearest first.
    pub(super) fn presentation_ancestors(&self) -> impl Iterator<Item = Rc<Self>> + use<> {
        std::iter::successors(self.presentation_parent(), |node| {
            node.presentation_parent()
        })
    }
}

impl Runtime {
    /// The handle of the mounted component `serial`.
    pub(super) fn id_of(&self, serial: u64) -> Option<WidgetId> {
        Some(WidgetId(self.entries.get(&serial)?.node.clone()))
    }
    /// What is mounted for `node` itself. Its serial alone is not enough once an
    /// application callback has run: that can replace the whole runtime, and the
    /// serials of the next one start over.
    pub(super) fn entry_of(&mut self, node: &Rc<Node>) -> Option<&mut Entry> {
        self.entries
            .get_mut(&node.serial)
            .filter(|entry| Rc::ptr_eq(&entry.node, node))
    }
    /// The mounted component `serial` and those it is presented in, nearest first.
    pub(super) fn presented_in(&self, serial: u64) -> impl Iterator<Item = &Entry> {
        self.path(serial, Node::presentation_parent_serial)
    }
    /// The mounted component `serial` and its owners, nearest first.
    pub(super) fn owned_by(&self, serial: u64) -> impl Iterator<Item = &Entry> {
        self.path(serial, Node::logical_parent_serial)
    }
    fn path(&self, serial: u64, parent: fn(&Node) -> Option<u64>) -> impl Iterator<Item = &Entry> {
        std::iter::successors(self.entries.get(&serial), move |entry| {
            self.entries.get(&parent(&entry.node)?)
        })
    }
    pub(super) fn presentation_parent_of(&self, serial: u64) -> Option<u64> {
        self.entries.get(&serial)?.node.presentation_parent_serial()
    }
    /// Whether `serial` is `ancestor` or presented in it.
    pub(super) fn descendant(&self, serial: u64, ancestor: u64) -> bool {
        serial == ancestor
            || self
                .presented_in(serial)
                .any(|entry| entry.node.serial == ancestor)
    }
    /// Whether `serial` is `ancestor` or belongs to it, on screen or detached.
    pub(super) fn owns(&self, ancestor: u64, serial: u64) -> bool {
        serial == ancestor
            || self
                .owned_by(serial)
                .any(|entry| entry.node.serial == ancestor)
    }
    /// The serials from `start` up through those it is presented in.
    pub(super) fn presentation_chain(&self, start: Option<u64>) -> impl Iterator<Item = u64> {
        start
            .into_iter()
            .flat_map(|serial| self.presented_in(serial))
            .map(|entry| entry.node.serial)
    }
    /// The serials from `start` up through its lifetime owners, for a cheap
    /// "is focus or capture inside this child" test per child.
    pub(super) fn ownership_chain(&self, start: Option<u64>) -> Vec<u64> {
        start
            .into_iter()
            .flat_map(|serial| self.owned_by(serial))
            .map(|entry| entry.node.serial)
            .collect()
    }
}
