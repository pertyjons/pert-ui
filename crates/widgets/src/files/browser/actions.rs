//! The actions beside the path: their buttons and their keys.
use super::FileBrowserController;
use crate::{
    Button, Component, Dynamic, Element, EventContext, Icon, InlineToggle, InputOutcome,
    Invalidation, KeyCode, KeyEvent, KeyTransition, KeyboardState, MeasureContext, Modifiers,
    Permission, Presence, Row, RuntimeError, SizeLimits, StringRole, Tooltip, UpdateContext,
    shared::{adopt::adopt_source, support::only_child_limits},
};

/// What a user can do with the folder shown, by button or key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    /// Open the picker a path is typed in.
    TypePath,
    /// Show the hidden entries or leave them out.
    ShowHidden,
    /// Ask the host for the folder's listing again.
    Refresh,
}
impl Action {
    /// The action of a key that is down, if it has one.
    fn of(event: KeyEvent, keyboard: &KeyboardState) -> Option<Self> {
        let modifiers = keyboard.chord_modifiers(event);
        let plain = modifiers == Modifiers::default();
        let primary = modifiers == Modifiers::PRIMARY;
        let shifted = Modifiers {
            shift: true,
            ..Modifiers::PRIMARY
        };
        let key = keyboard.control_key(event);
        // On macOS Cmd+H hides the application.
        if cfg!(target_os = "macos") {
            return match key {
                KeyCode::KeyL if primary => Some(Self::TypePath),
                KeyCode::KeyR if primary => Some(Self::Refresh),
                KeyCode::Period if modifiers == shifted => Some(Self::ShowHidden),
                _ => None,
            };
        }
        match key {
            KeyCode::F5 if plain => Some(Self::Refresh),
            KeyCode::KeyH if primary => Some(Self::ShowHidden),
            KeyCode::KeyL if primary => Some(Self::TypePath),
            _ => None,
        }
    }
    fn perform(self, controller: &FileBrowserController) -> Result<(), RuntimeError> {
        match self {
            Self::TypePath => controller.type_path(),
            Self::ShowHidden => controller.set_show_hidden(!controller.show_hidden().get()?),
            Self::Refresh => controller.refresh(),
        }
    }
}

/// The switch for hidden entries, which shows the controller's choice.
fn hidden_switch(controller: &FileBrowserController) -> Element {
    let switched = controller.clone();
    let switch = Dynamic::new(controller.show_hidden(), move |_, &shown| {
        let name = switched.text(StringRole::FileBrowserShowHidden);
        let acting = switched.clone();
        let toggle = InlineToggle::controlled(shown, name.clone(), move |_, shown| {
            acting.set_show_hidden(shown)
        });
        let toggle = Element::new("show-hidden", toggle.icon(Icon::Visibility));
        Element::new("show-hidden-tip", Tooltip::new(toggle, name)).structural()
    });
    Element::new("hidden", switch).structural()
}
/// The button, keyed `key`, that performs `action`.
fn action_button(
    controller: &FileBrowserController,
    key: &str,
    icon: Icon,
    name: StringRole,
    action: Action,
) -> Element {
    let name = controller.text(name);
    let acting = controller.clone();
    let button = Button::icon(icon, name.clone(), move |_| action.perform(&acting));
    let button = Element::new(key, button.frameless());
    Element::new(format!("{key}-tip"), Tooltip::new(button, name)).structural()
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
    controller: FileBrowserController,
    notifier: Option<crate::Notifier>,
}
impl Actions {
    pub(super) fn new(controller: &FileBrowserController, offered: Permission) -> Self {
        let button = |key, icon, name, action| action_button(controller, key, icon, name, action);
        let buttons = [
            button(
                "type-path",
                Icon::Edit,
                StringRole::FileBrowserTypePath,
                Action::TypePath,
            ),
            hidden_switch(controller),
            button(
                "refresh",
                Icon::Refresh,
                StringRole::FileBrowserRefresh,
                Action::Refresh,
            ),
        ];
        Self {
            buttons: Some(Element::new("buttons", Row::new(buttons)).structural()),
            offered,
            shown: true,
            controller: controller.clone(),
            notifier: None,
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
        if !self.shown {
            // The path field is beside the buttons and goes with them; closing
            // it writes signals, which an update may not.
            self.notifier.get_or_insert_with(|| cx.notifier()).request();
        }
        Ok(())
    }
    fn deliver_notifications(&mut self, _: &mut EventContext) -> Result<(), RuntimeError> {
        if self.shown {
            return Ok(());
        }
        self.controller.stop_typing()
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
