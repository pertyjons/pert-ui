//! Sends keys and text to what has the focus.

use super::{Key, Sent, Stop, disabled, focused, hand::Hand, lineage, record, unsent};
use crate::InputRefusal;
use pert_ui::{
    Point, PressTarget, Runtime,
    host::HostIntegration,
    inspection::{ComponentInspection, SemanticAction, Semantics},
};

/// The most rounds of work, each caused by the one before, to wait for.
const ROUNDS: usize = 16;

/// Carries out what is pending in every window, and what that leads to, as a
/// key does before it looks for its recipient. What is checked after this holds
/// when the key is sent. An interface that never comes to rest takes keys too,
/// so after so many rounds the focus is taken to be where it stays.
fn settle(hand: &mut Hand<'_>) -> Result<(), Stop> {
    for _ in 0..ROUNDS {
        let settled = hand.ui.flush_windows(hand.ui.now()).map(drop);
        settled.map_err(|error| hand.failed(error))?;
        let due = hand.ui.next_deadline();
        if due.is_none_or(|due| due > hand.ui.now()) {
            break;
        }
    }
    Ok(())
}

/// The focused component, if it is `id` or inside it.
fn focus_in(ui: &Runtime, id: u64) -> Result<ComponentInspection, Stop> {
    let missing = InputRefusal::NotFocused { id };
    let focused = ui.focused().ok_or(missing.clone())?;
    let mut path = lineage(ui, ui.inspection_id(&focused).map_err(unsent)?);
    if !path.iter().any(|record| record.id == id) {
        return Err(missing.into());
    }
    Ok(path.swap_remove(0))
}

/// Refuses keys and text in a window that waits for a dialog in another one.
/// The runtime says so of every point that is outside the dialog.
fn admits_keys(ui: &Runtime) -> Result<(), Stop> {
    let window = ui.current_window();
    let Ok(PressTarget::Blocked { surface, .. }) = ui.press_target(&window, Point::default())
    else {
        return Ok(());
    };
    let by = ui.inspection_id(&surface).map_err(unsent)?;
    match record(ui, by) {
        Some(dialog) if dialog.window != window.id() => Err(InputRefusal::Blocked { by }.into()),
        _ => Ok(()),
    }
}

/// The component that a key goes to first, which must be in `focus` if given.
pub(super) fn key_recipient(
    ui: &Runtime,
    focus: Option<u64>,
) -> Result<Option<ComponentInspection>, Stop> {
    match focus {
        Some(id) => focus_in(ui, id).map(Some),
        None => focused(ui).map_err(unsent),
    }
}

/// The same once everything has come to rest and the window takes keys.
pub(super) fn ready_recipient(
    hand: &mut Hand<'_>,
    focus: Option<u64>,
) -> Result<Option<ComponentInspection>, Stop> {
    settle(hand)?;
    admits_keys(hand.ui)?;
    key_recipient(hand.ui, focus)
}

pub(super) fn type_key(
    hand: &mut Hand<'_>,
    key: Key,
    count: u8,
    focus: Option<u64>,
) -> Result<Sent, Stop> {
    let recipient = ready_recipient(hand, focus)?;
    hand.holding(key.modifiers, |hand| {
        for _ in 0..count {
            // An earlier one, or a modifier, can have moved the focus.
            if let Some(id) = focus {
                settle(hand)?;
                focus_in(hand.ui, id)?;
            }
            hand.tap(key)?;
        }
        Ok(())
    })?;
    Ok(Sent::to(recipient))
}

pub(super) fn type_text(hand: &mut Hand<'_>, focus: Option<u64>, text: &str) -> Result<Sent, Stop> {
    let editor = ready_recipient(hand, focus)?.ok_or(InputRefusal::NothingFocused)?;
    let id = focus.unwrap_or(editor.id);
    if disabled(&editor) {
        return Err(InputRefusal::Disabled { id }.into());
    }
    let semantics = editor.details.semantics.as_ref();
    let is = |state: fn(&Semantics) -> bool| semantics.is_some_and(state);
    if is(|semantics| semantics.read_only) {
        return Err(InputRefusal::ReadOnly { id }.into());
    }
    // A number at rest has no editor before the first characters, and one that
    // conceals its text does not tell of it.
    let edits = |hand: &Hand<'_>| hand.ui.interaction_state().text_input_active;
    let active = edits(hand);
    if !active && !is(|semantics| semantics.actions.contains(&SemanticAction::SetValue)) {
        return Err(InputRefusal::NotAnEditor { id }.into());
    }
    let concealed = is(|semantics| semantics.protected);
    let to = hand.ui.focused();
    let to = to.ok_or(InputRefusal::NotFocused { id })?;
    if !hand.text(&to, text)? {
        return Err(InputRefusal::NotFocused { id }.into());
    }
    if !active && !concealed {
        hand.flush()?;
        let begun = edits(hand) && focus_in(hand.ui, id).is_ok();
        // One without an editor may have taken the text all the same.
        let same = || record(hand.ui, editor.id).is_some_and(|now| now.details == editor.details);
        if !begun && same() {
            hand.note(false);
        }
    }
    Ok(Sent::to(Some(editor)))
}
