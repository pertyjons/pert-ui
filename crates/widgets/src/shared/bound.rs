//! What a control that edits one value through a binding keeps about it.

use crate::shared::{
    access::{Access, Mode},
    control_binding::{Reading, ValueBinding, same_binding},
    press::Press,
};
use crate::{EventContext, Revision, RuntimeError, UpdateContext};
use std::rc::Rc;

/// The value a control shows and edits, with who may edit it and the press
/// that does. `P` is the part of the control a press started on.
pub(crate) struct Bound<T, P = ()> {
    pub(crate) binding: Rc<dyn ValueBinding<T>>,
    pub(crate) access: Access,
    pub(crate) press: Press<P>,
    /// The revision last read, which the next edit expects.
    pub(crate) revision: Revision,
}

/// What a new description changed about a [`Bound`] value.
#[derive(Clone, Copy, Debug)]
pub(crate) struct BoundChange {
    /// The value comes from another binding.
    pub(crate) rebound: bool,
    pub(crate) access: bool,
}

impl<T: 'static, P> Bound<T, P> {
    pub(crate) fn new(binding: Rc<dyn ValueBinding<T>>) -> Self {
        Self {
            binding,
            access: Access::default(),
            press: Press::default(),
            revision: Revision::INITIAL,
        }
    }
    pub(crate) fn mode(&self) -> Mode {
        self.access.mode()
    }
    /// Takes over another description's binding and permissions. A press ends
    /// when either no longer lets it change the value it started on.
    pub(crate) fn reconcile(&mut self, next: Self) -> BoundChange {
        let rebound = !same_binding(&self.binding, &next.binding);
        if rebound {
            self.binding = next.binding;
            self.revision = Revision::INITIAL;
        }
        let access = self.access.reconcile(next.access);
        if rebound || !self.mode().is_editable() {
            self.press.end();
        }
        BoundChange { rebound, access }
    }
    /// Reads the binding, first releasing the pointer of a press that ended
    /// since the last update. The caller checks what it read before
    /// [`Self::accept`] makes it the control's state, and then settles the
    /// press.
    pub(crate) fn read(&mut self, cx: &mut UpdateContext) -> Result<Reading<T>, RuntimeError> {
        self.press.release_ended(cx);
        self.binding.read(cx)
    }
    /// Takes over the access and revision of a reading, and returns whether
    /// the revision is the one read before.
    pub(crate) fn accept(
        &mut self,
        cx: &mut UpdateContext,
        reading: &Reading<T>,
    ) -> Result<bool, RuntimeError> {
        self.access.read_with(cx, reading.mode)?;
        let same_revision = reading.revision == self.revision;
        self.revision = reading.revision;
        Ok(same_revision)
    }
    /// Writes a value the user chose, and returns whether it was accepted.
    pub(crate) fn choose(&self, cx: &mut EventContext, value: T) -> Result<bool, RuntimeError> {
        self.binding.choose(cx, value, self.revision)
    }
}
