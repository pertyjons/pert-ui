//! The on/off value behind a checkbox, a switch and an inline toggle.

use crate::shared::{
    bound::Bound,
    control_binding::{Controlled, ValueBinding},
};
use crate::*;
use std::rc::Rc;

pub(crate) type BooleanHandler =
    Box<dyn FnMut(&mut EventContext, bool) -> Result<(), RuntimeError>>;

/// A value that a press toggles.
pub(crate) struct BooleanValue {
    pub(crate) bound: Bound<bool>,
    pub(crate) checked: bool,
    pub(crate) on_change: Option<BooleanHandler>,
}

impl BooleanValue {
    pub(crate) fn new(binding: Rc<dyn ValueBinding<bool>>) -> Self {
        Self {
            bound: Bound::new(binding),
            checked: false,
            on_change: None,
        }
    }
    /// A value the application keeps and describes again after each change.
    pub(crate) fn controlled(checked: bool, on_change: BooleanHandler) -> Self {
        Self {
            checked,
            on_change: Some(on_change),
            ..Self::new(Rc::new(Controlled(checked)))
        }
    }
    /// Takes over another description, and returns whether it needs a repaint.
    pub(crate) fn reconcile(&mut self, next: Self) -> bool {
        if let Some(checked) = Controlled::described(&*next.bound.binding) {
            self.checked = checked;
        }
        self.on_change = next.on_change;
        let change = self.bound.reconcile(next.bound);
        change.rebound || change.access
    }
    /// Reads the value, and returns the name its binding gives it. A changed
    /// revision ends a press instead of retargeting it.
    pub(crate) fn update(
        &mut self,
        cx: &mut UpdateContext,
    ) -> Result<Option<String>, RuntimeError> {
        let reading = self.bound.read(cx)?;
        let same_revision = self.bound.accept(cx, &reading)?;
        self.checked = reading.value;
        let keep = same_revision && self.bound.mode().is_editable();
        self.bound.press.settle(cx, keep);
        Ok(reading.name)
    }
    fn toggle(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        let next = !self.bound.binding.current()?;
        if self.bound.choose(cx, next)?
            && let Some(handler) = &mut self.on_change
        {
            handler(cx, next)?;
        }
        Ok(())
    }
    pub(crate) fn pointer(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        let usable = self.bound.mode().is_editable();
        let (activated, outcome) = self.bound.press.pointer(cx, event, usable)?;
        if activated {
            self.toggle(cx)?;
        }
        Ok(outcome)
    }
    pub(crate) fn keyboard(
        &mut self,
        cx: &mut EventContext,
        event: KeyEvent,
        keys: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        let usable = self.bound.mode().is_editable();
        let (activated, outcome) = self.bound.press.keyboard(cx, event, keys, usable);
        if activated {
            self.toggle(cx)?;
        }
        Ok(outcome)
    }
}
