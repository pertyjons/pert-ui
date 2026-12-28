//! Key chords of editable text.

use crate::*;

/// Whether the platform's command modifier is held without extra non-Shift
/// modifiers: Command on macOS, Control elsewhere. The editors and
/// `SelectableText` share it.
pub(crate) fn command_modifier(m: crate::Modifiers) -> bool {
    if cfg!(target_os = "macos") {
        m.super_key && !m.control && !m.alt
    } else {
        m.control && !m.alt && !m.super_key
    }
}

/// Whether the platform's word-movement modifier is held without extra
/// non-Shift modifiers: Option on macOS, Control elsewhere.
pub(crate) fn word_modifier(m: crate::Modifiers) -> bool {
    if cfg!(target_os = "macos") {
        m.alt && !m.control && !m.super_key
    } else {
        m.control && !m.alt && !m.super_key
    }
}

/// The selection movement a navigation key asks for, as the editors map it:
/// arrows by grapheme or, with the word modifier, by word; Up and Down by
/// line; Home and End to the line's ends; with the command modifier, to the
/// text's ends (and on macOS Command+Left/Right to the line's ends). Shift is
/// the caller's: it extends instead of moving.
pub(crate) fn key_movement(code: KeyCode, m: crate::Modifiers) -> Option<TextMovement> {
    let (command, word) = (command_modifier(m), word_modifier(m));
    match code {
        KeyCode::ArrowLeft if cfg!(target_os = "macos") && command => Some(TextMovement::LineStart),
        KeyCode::ArrowRight if cfg!(target_os = "macos") && command => Some(TextMovement::LineEnd),
        KeyCode::ArrowLeft => Some(if word {
            TextMovement::WordLeft
        } else {
            TextMovement::Left
        }),
        KeyCode::ArrowRight => Some(if word {
            TextMovement::WordRight
        } else {
            TextMovement::Right
        }),
        KeyCode::ArrowUp => Some(if command {
            TextMovement::Start
        } else {
            TextMovement::Up
        }),
        KeyCode::ArrowDown => Some(if command {
            TextMovement::End
        } else {
            TextMovement::Down
        }),
        KeyCode::Home => Some(if command {
            TextMovement::Start
        } else {
            TextMovement::LineStart
        }),
        KeyCode::End => Some(if command {
            TextMovement::End
        } else {
            TextMovement::LineEnd
        }),
        _ => None,
    }
}

/// The text-phase answer to a key an owner handled as `outcome`.
pub(crate) fn text_key_outcome(outcome: InputOutcome) -> TextKeyOutcome {
    if outcome == InputOutcome::Handled {
        TextKeyOutcome::Handled
    } else {
        TextKeyOutcome::Ignored
    }
}

/// What an editor answers for a key after its editing gave `outcome`. A key it
/// did not handle but that types text claims that text, whether or not the
/// editor accepts it (read only, refused binding), so a command bound to the
/// same key never runs while an editor is focused. Other keys bubble.
pub(crate) fn edited_text_key(
    outcome: InputOutcome,
    cx: &EventContext,
    input: CommandKeyInput,
    transition: KeyTransition,
) -> TextKeyOutcome {
    let modifiers = cx.modifiers();
    if outcome == InputOutcome::Handled {
        TextKeyOutcome::Handled
    } else if input.has_text
        && !modifiers.super_key
        && (!modifiers.control || modifiers.alt)
        && transition.is_down()
    {
        TextKeyOutcome::InsertText
    } else {
        TextKeyOutcome::Ignored
    }
}
