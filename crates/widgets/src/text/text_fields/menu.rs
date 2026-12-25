//! The clipboard menu of a text field.

use crate::shared::support::rect;
use crate::*;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

// Wrapper-owned edit state travels with text through undo. Plain text uses (),
// numeric editors retain the exact value represented by a rounded step display.
/// The built-in clipboard menu a bound editor owns.
///
/// Availability is decided once when the menu opens, from the selection and one
/// clipboard read, and published through bindings the retained list reevaluates.
pub(crate) struct FieldMenu {
    pub(crate) open: Signal<bool>,
    /// Last value read through the editor's update, so `child_visible` reports a
    /// subscribed decision. An untracked read here would never reevaluate, and the
    /// menu would stay on screen after an action closed it.
    pub(crate) shown: bool,
    pub(crate) available: Vec<(crate::TextCommand, Signal<bool>)>,
    /// Filled by the editor's first update, so the actions can name their target.
    ///
    /// Weak on purpose: the menu's actions live in the editor's own child subtree,
    /// so holding the editor's node here would keep the mount alive forever.
    pub(crate) target: Rc<RefCell<Option<crate::WeakWidgetId>>>,
    pub(crate) position: Cell<Option<Point>>,
    pub(crate) items: Option<Element>,
}

impl FieldMenu {
    /// The five clipboard actions, in the order the menu shows them.
    pub(crate) const ACTIONS: [(crate::TextCommand, &'static str, crate::StringRole); 5] = [
        (
            crate::TextCommand::Copy,
            "copy",
            crate::StringRole::TextCopy,
        ),
        (crate::TextCommand::Cut, "cut", crate::StringRole::TextCut),
        (
            crate::TextCommand::Paste,
            "paste",
            crate::StringRole::TextPaste,
        ),
        (
            crate::TextCommand::PasteBefore,
            "paste-before",
            crate::StringRole::TextPasteBefore,
        ),
        (
            crate::TextCommand::PasteAfter,
            "paste-after",
            crate::StringRole::TextPasteAfter,
        ),
    ];

    pub(crate) fn new(value: &Signal<String>) -> Result<Self, ChoiceError> {
        let strings = value.ui_settings().current_strings();
        Self::with_actions(&Self::ACTIONS, &strings, |initial| value.sibling(initial))
    }
    /// A menu of `actions`, with its state in signals `signal` creates.
    pub(crate) fn with_actions(
        actions: &[(crate::TextCommand, &'static str, crate::StringRole)],
        strings: &crate::UiStrings,
        mut signal: impl FnMut(bool) -> Signal<bool>,
    ) -> Result<Self, ChoiceError> {
        let open = signal(false);
        let target: Rc<RefCell<Option<crate::WeakWidgetId>>> = Rc::new(RefCell::new(None));
        let mut available = Vec::new();
        let mut items = Vec::new();
        for &(command, key, role) in actions {
            let enabled = signal(false);
            available.push((command, enabled.clone()));
            let target = target.clone();
            // The rows follow the installed string table while the menu is
            // retained; the current text is the fallback.
            let label = TextSource::from_role_initial(role, strings.text(role));
            let item = MenuItem::new(key, label, move |cx: &mut EventContext| {
                // The action names its editor explicitly; the runtime delivers
                // it in this flush's event phase, so focus is never moved.
                if let Some(id) = target
                    .borrow()
                    .as_ref()
                    .and_then(crate::WeakWidgetId::upgrade)
                {
                    cx.request_text_command(&id, command)?;
                }
                Ok(())
            })
            .enabled(enabled.read_only());
            items.push(item);
        }
        Ok(Self {
            items: Some(crate::overlays::menu::owned_menu(&open, items)?),
            open,
            shown: false,
            available,
            target,
            position: Cell::new(None),
        })
    }
}

/// Places an open clipboard menu at its request position, or below its owner
/// for a keyboard request, clamped to the viewport, the way every other
/// context menu is placed.
pub(crate) fn place_menu(
    cx: &mut ArrangeContext<'_>,
    size: Size,
    menu: Option<&FieldMenu>,
) -> Result<(), RuntimeError> {
    if cx.is_empty() {
        return Ok(());
    }
    let viewport = cx.measurement().viewport();
    let wanted = cx.measure(
        0,
        Constraints::new(Some(viewport.width()), Some(viewport.height()))?,
    )?;
    let (x, y) = menu
        .and_then(|menu| menu.position.get())
        .map_or((0.0, size.height()), |p| (p.x(), p.y()));
    cx.place(
        0,
        rect(
            x,
            y,
            wanted.width().min(viewport.width()),
            wanted.height().min(viewport.height()),
        )?,
    )
}
