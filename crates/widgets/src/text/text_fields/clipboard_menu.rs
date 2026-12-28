//! The clipboard menu of text fields and custom text surfaces.
use crate::shared::support::rect;
use crate::{
    ArrangeContext, ClipboardError, Constraints, EventContext, Invalidation, MenuItem, Point,
    RuntimeError, Signal, Size, StringRole, TextCommand, TextSource, UpdateContext,
};
use std::cell::Cell;

/// The key of the menu among its owner's children.
pub(crate) const MENU_KEY: &str = "menu";

/// The row key and the label of a command in a clipboard menu.
fn row(command: TextCommand) -> Option<(&'static str, StringRole)> {
    Some(match command {
        TextCommand::Copy => ("copy", StringRole::TextCopy),
        TextCommand::Cut => ("cut", StringRole::TextCut),
        TextCommand::Paste => ("paste", StringRole::TextPaste),
        TextCommand::PasteBefore => ("paste-before", StringRole::TextPasteBefore),
        TextCommand::PasteAfter => ("paste-after", StringRole::TextPasteAfter),
        TextCommand::SelectAll => ("select-all", StringRole::TextSelectAll),
        _ => return None,
    })
}

/// A mounted menu.
struct Mounted {
    open: Signal<bool>,
    /// `open` as last read in an update. An untracked read would never be
    /// reevaluated, and the menu would stay on screen after an action closed
    /// it.
    shown: bool,
    /// Decided once when the menu opens, so its rows need no polling.
    available: Vec<(TextCommand, Signal<bool>)>,
    position: Cell<Option<Point>>,
}

/// A custom text component's clipboard menu. The owner implements
/// [`crate::Component::text_command`] and forwards child visibility,
/// arrangement and dismissal. The menu owns the only child (key `menu`),
/// which the owner exposes as [`crate::SurfaceKind::ContextMenu`].
/// Actions target the original component without retaining its mount.
pub struct TextClipboardMenu {
    commands: &'static [TextCommand],
    mounted: Option<Mounted>,
}
impl Default for TextClipboardMenu {
    fn default() -> Self {
        Self::of(&[
            TextCommand::Copy,
            TextCommand::Cut,
            TextCommand::Paste,
            TextCommand::SelectAll,
        ])
    }
}
impl std::fmt::Debug for TextClipboardMenu {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextClipboardMenu")
            .field("visible", &self.visible())
            .finish()
    }
}
impl TextClipboardMenu {
    /// A menu of `commands`, in the order it shows them.
    pub(crate) const fn of(commands: &'static [TextCommand]) -> Self {
        Self {
            commands,
            mounted: None,
        }
    }
    /// Call on every update of the same owner. The first call requests the
    /// menu child. Later calls track visibility and translated labels.
    ///
    /// # Errors
    /// Propagates runtime binding and menu construction errors.
    pub fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        if self.mounted.is_none() {
            let strings = cx.strings()?;
            let open = cx.signal(false);
            let mut available = Vec::new();
            let mut items = Vec::new();
            for &command in self.commands {
                let Some((key, role)) = row(command) else {
                    continue;
                };
                let enabled = cx.signal(false);
                available.push((command, enabled.clone()));
                // Weak, because the row lives below its target.
                let target = cx.id().downgrade();
                // The rows follow the installed string table while the menu is
                // retained; the current text is the fallback.
                let label = TextSource::from_role_initial(role, strings.text(role));
                let item = MenuItem::new(key, label, move |cx: &mut EventContext| {
                    // The action names its target; the runtime delivers it in
                    // this flush's event phase, so focus is never moved.
                    match target.upgrade() {
                        Some(id) => cx.request_text_command(&id, command),
                        None => Ok(()),
                    }
                });
                items.push(item.enabled(enabled.read_only()));
            }
            cx.request_children(vec![crate::overlays::menu::owned_menu(&open, items)?]);
            self.mounted = Some(Mounted {
                open,
                shown: false,
                available,
                position: Cell::new(None),
            });
        }
        if let Some(menu) = &mut self.mounted {
            // Subscribing here is what hides the menu again once an action,
            // Escape or an outside press closes it.
            menu.shown = cx.read(&menu.open)?;
        }
        Ok(())
    }
    /// Latest subscribed visibility for the owner's menu child.
    #[must_use]
    pub fn visible(&self) -> bool {
        self.mounted.as_ref().is_some_and(|menu| menu.shown)
    }
    /// Whether an update has built the menu, so that it can open.
    pub(crate) fn is_built(&self) -> bool {
        self.mounted.is_some()
    }
    /// Opens at a local logical point or below the owner for a keyboard
    /// request. Test command availability using the current selection and
    /// permissions. Paste also requires a nonempty clipboard, which is read
    /// only when a paste command is available.
    ///
    /// # Errors
    /// Propagates clipboard and signal errors. An absent clipboard disables Paste.
    pub fn open(
        &self,
        cx: &EventContext,
        position: Option<Point>,
        available: impl Fn(TextCommand) -> bool,
    ) -> Result<(), RuntimeError> {
        let Some(menu) = &self.mounted else {
            return Ok(());
        };
        let pastes = |command| {
            matches!(
                command,
                TextCommand::Paste | TextCommand::PasteBefore | TextCommand::PasteAfter
            )
        };
        let states: Vec<_> = menu
            .available
            .iter()
            .map(|(command, state)| (pastes(*command), state, available(*command)))
            .collect();
        // Read once, and only when it decides something.
        let clipboard = states.iter().any(|&(paste, _, allowed)| paste && allowed)
            && match cx.clipboard_text() {
                Ok(s) => !s.is_empty(),
                Err(RuntimeError::Clipboard(
                    ClipboardError::Unavailable | ClipboardError::NoText,
                )) => false,
                Err(e) => return Err(e),
            };
        for (paste, state, allowed) in states {
            state.set(allowed && (clipboard || !paste))?;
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
        if let Some(menu) = &self.mounted {
            menu.open.set(false)?
        }
        Ok(())
    }
    /// Places the menu child during arrangement of the owner.
    ///
    /// # Errors
    /// Propagates child measurement and placement errors.
    pub fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        if cx.is_empty() {
            return Ok(());
        }
        let viewport = cx.measurement().viewport();
        let (width, height) = (viewport.width(), viewport.height());
        let wanted = cx.measure(0, Constraints::new(Some(width), Some(height))?)?;
        let (x, y) = self
            .mounted
            .as_ref()
            .and_then(|menu| menu.position.get())
            .map_or((0.0, size.height()), |at| (at.x(), at.y()));
        cx.place(
            0,
            rect(x, y, wanted.width().min(width), wanted.height().min(height))?,
        )
    }
}
