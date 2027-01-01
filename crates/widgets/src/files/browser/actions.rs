//! The actions beside the path: their buttons and their keys.
use super::FileBrowserController;
use crate::{
    Button, Component, Element, Icon, InputOutcome, Invalidation, KeyCode, KeyEvent, KeyTransition,
    KeyboardState, MeasureContext, Modifiers, Permission, Presence, Row, RuntimeError, SizeLimits,
    StringRole, Tooltip, UpdateContext,
    shared::{adopt::adopt_source, support::only_child_limits},
};

/// What a user can do with the folder shown, by button or key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    /// Ask the host for the folder's listing again.
    Refresh,
}
impl Action {
    /// The action of a key that is down, if it has one.
    fn of(event: KeyEvent, keyboard: &KeyboardState) -> Option<Self> {
        let modifiers = keyboard.chord_modifiers(event);
        let refreshes = if cfg!(target_os = "macos") {
            event.code == KeyCode::KeyR && modifiers == Modifiers::PRIMARY
        } else {
            keyboard.control_key(event) == KeyCode::F5 && modifiers == Modifiers::default()
        };
        refreshes.then_some(Self::Refresh)
    }
    fn perform(self, controller: &FileBrowserController) -> Result<(), RuntimeError> {
        match self {
            Self::Refresh => controller.refresh(),
        }
    }
    fn button(self, controller: &FileBrowserController) -> Element {
        let (key, icon, name) = match self {
            Self::Refresh => ("refresh", Icon::Refresh, StringRole::FileBrowserRefresh),
        };
        let name = controller.text(name);
        let acting = controller.clone();
        let button = Button::icon(icon, name.clone(), move |_| self.perform(&acting)).frameless();
        Element::new(
            format!("{key}-tip"),
            Tooltip::new(Element::new(key, button), name),
        )
        .structural()
    }
}

/// Does what `event` asks of the folder `controller` shows. Every key that has
/// an action is handled, also when it repeats, which does nothing more.
pub(in crate::files) fn action_key(
    controller: &FileBrowserController,
    event: KeyEvent,
    keyboard: &KeyboardState,
) -> Result<InputOutcome, RuntimeError> {
    let Some(action) = Action::of(event, keyboard).filter(|_| event.transition.is_down()) else {
        return Ok(InputOutcome::Ignored);
    };
    if event.transition == KeyTransition::Pressed {
        action.perform(controller)?;
    }
    Ok(InputOutcome::Handled)
}

/// The buttons, shown while they are offered.
pub(super) struct Actions {
    buttons: Option<Element>,
    offered: Permission,
    shown: bool,
}
impl Actions {
    pub(super) fn new(controller: &FileBrowserController, offered: Permission) -> Self {
        let buttons = [Action::Refresh].map(|action| action.button(controller));
        Self {
            buttons: Some(Element::new("buttons", Row::new(buttons)).structural()),
            offered,
            shown: true,
        }
    }
}
impl Component for Actions {
    fn take_children(&mut self) -> Vec<Element> {
        self.buttons.take().into_iter().collect()
    }
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        adopt_source(&mut self.offered, next.offered).then_some(Invalidation::Layout)
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.shown = self.offered.read(cx)?;
        Ok(())
    }
    fn presence(&self, children: &[Presence]) -> Presence {
        if self.shown {
            Presence::combined(children)
        } else {
            Presence::Hidden
        }
    }
    fn child_visible(&self, _: &str) -> bool {
        self.shown
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        only_child_limits(cx)
    }
}
