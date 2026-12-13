//! Clipboard commands for custom text surfaces.
use super::{FieldMenu, place_menu};
use crate::{
    ArrangeContext, ClipboardError, EventContext, Invalidation, Point, RuntimeError, Size,
    StringRole, TextCommand, UpdateContext,
};

/// A custom text component's clipboard menu. The owner implements
/// [`crate::Component::text_command`] and forwards child visibility,
/// arrangement and dismissal. The menu owns the only child (key `menu`),
/// which the owner exposes as [`crate::SurfaceKind::ContextMenu`].
/// Actions target the original component without retaining its mount.
#[derive(Default)]
pub struct TextClipboardMenu(Option<FieldMenu>);
impl std::fmt::Debug for TextClipboardMenu {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextClipboardMenu")
            .field("visible", &self.visible())
            .finish()
    }
}
impl TextClipboardMenu {
    /// Call on every update of the same owner. The first call requests the
    /// menu child. Later calls track visibility and translated labels.
    ///
    /// # Errors
    /// Propagates runtime binding and menu construction errors.
    pub fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        if self.0.is_none() {
            let strings = cx.strings()?;
            let mut menu = FieldMenu::with_actions(
                &[
                    (TextCommand::Copy, "copy", StringRole::TextCopy),
                    (TextCommand::Cut, "cut", StringRole::TextCut),
                    (TextCommand::Paste, "paste", StringRole::TextPaste),
                    (
                        TextCommand::SelectAll,
                        "select-all",
                        StringRole::TextSelectAll,
                    ),
                ],
                &strings,
                |value| cx.signal(value),
            )?;
            *menu.target.borrow_mut() = Some(std::rc::Rc::downgrade(&cx.id().0));
            cx.request_children(menu.items.take().into_iter().collect());
            self.0 = Some(menu);
        }
        if let Some(menu) = &mut self.0 {
            menu.shown = cx.read(&menu.open)?
        }
        Ok(())
    }
    /// Latest subscribed visibility for the owner's menu child.
    #[must_use]
    pub fn visible(&self) -> bool {
        self.0.as_ref().is_some_and(|m| m.shown)
    }
    /// Opens at a local logical point or below the owner for a keyboard
    /// request. Test command availability using the current selection and
    /// permissions. Paste also requires a nonempty clipboard.
    ///
    /// # Errors
    /// Propagates clipboard and signal errors. An absent clipboard disables Paste.
    pub fn open(
        &self,
        cx: &EventContext,
        position: Option<Point>,
        available: impl Fn(TextCommand) -> bool,
    ) -> Result<(), RuntimeError> {
        let Some(menu) = &self.0 else { return Ok(()) };
        let paste = available(TextCommand::Paste)
            && match cx.clipboard_text() {
                Ok(s) => !s.is_empty(),
                Err(RuntimeError::Clipboard(
                    ClipboardError::Unavailable | ClipboardError::NoText,
                )) => false,
                Err(e) => return Err(e),
            };
        for (command, state) in &menu.available {
            state.set(if *command == TextCommand::Paste {
                paste
            } else {
                available(*command)
            })?;
        }
        menu.position.set(position);
        menu.open.set(true)?;
        cx.invalidate(Invalidation::Layout);
        Ok(())
    }
    /// Closes the menu from an event, including surface dismissal.
    ///
    /// # Errors
    /// Propagates a refused signal write.
    pub fn dismiss(&self) -> Result<(), RuntimeError> {
        if let Some(menu) = &self.0 {
            menu.open.set(false)?
        }
        Ok(())
    }
    /// Places the menu child during arrangement of the owner.
    ///
    /// # Errors
    /// Propagates child measurement and placement errors.
    pub fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        place_menu(cx, size, self.0.as_ref())
    }
}
