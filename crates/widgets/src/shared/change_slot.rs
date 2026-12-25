//! A change handler that follows redescription.

use crate::*;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

/// The application's report of a committed user write.
pub(crate) type ChangeHandler =
    Box<dyn FnMut(&mut crate::EventContext, Color) -> Result<(), RuntimeError>>;
/// The handler a picker reports through, shared with the [`Popover`] of
/// [`ColorPicker::into_popover`] so that a new description reaches it.
pub(crate) type ChangeSlot = Rc<HandlerSlot>;

/// `ColorPicker::on_change`, following redescription.
#[derive(Default)]
pub(crate) struct HandlerSlot {
    pub(crate) handler: RefCell<Option<ChangeHandler>>,
    /// Advances whenever a description replaces the handler, so a handler
    /// that is running when that happens is not put back afterwards.
    generation: Cell<u64>,
}
impl HandlerSlot {
    /// Installs the handler of a new description, or none.
    pub(crate) fn replace_from(&self, next: &Self) {
        let handler = next.handler.borrow_mut().take();
        *self.handler.borrow_mut() = handler;
        self.generation.set(self.generation.get().wrapping_add(1));
    }
    /// Calls the handler with a committed color. No borrow is held while it
    /// runs; a handler a new description installed meanwhile is kept, and
    /// otherwise this one is put back, also after an error, so the next
    /// write reports again.
    pub(crate) fn call(
        &self,
        cx: &mut crate::EventContext,
        color: Color,
    ) -> Result<(), RuntimeError> {
        let Some(mut handler) = self.handler.borrow_mut().take() else {
            return Ok(());
        };
        let generation = self.generation.get();
        let result = handler(cx, color);
        if self.generation.get() == generation {
            *self.handler.borrow_mut() = Some(handler);
        }
        result
    }
}
