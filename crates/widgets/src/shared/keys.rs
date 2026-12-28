//! Keyboard and pointer conventions shared by controls.

use pert_ui_runtime::{
    EditorTrigger, FocusDirection, InputOutcome, KeyCode, KeyEvent, KeyTransition, KeyboardState,
    Modifiers,
};

use crate::shared::axis::Axis;

/// Coarse, normal and fine normalized steps for keyboard-driven value controls.
pub(crate) const VALUE_STEP: f32 = 0.01;
pub(crate) const VALUE_FINE_STEP: f32 = 0.001;
pub(crate) const VALUE_PAGE_STEP: f32 = 0.1;

/// Whether a key event reaching an activatable control belongs to it.
pub(crate) fn key_result(code: KeyCode, armed: bool, modifiers: Modifiers) -> InputOutcome {
    if armed || (code != KeyCode::Escape && modifiers == Modifiers::default()) {
        InputOutcome::Handled
    } else {
        InputOutcome::Ignored
    }
}

/// What a navigation key does to a value on a range.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ValueKey {
    /// Moves by a step.
    Step { forward: bool },
    /// Moves by a coarse step.
    Page { forward: bool },
    /// Goes to the start of the range.
    Start,
    /// Goes to the end of the range.
    End,
}

/// The value movement of `code`: arrows step, Page keys move coarsely, and
/// Home and End go to the ends.
pub(crate) fn value_key(code: KeyCode) -> Option<ValueKey> {
    Some(match code {
        KeyCode::ArrowLeft | KeyCode::ArrowDown => ValueKey::Step { forward: false },
        KeyCode::ArrowRight | KeyCode::ArrowUp => ValueKey::Step { forward: true },
        KeyCode::PageDown => ValueKey::Page { forward: false },
        KeyCode::PageUp => ValueKey::Page { forward: true },
        KeyCode::Home => ValueKey::Start,
        KeyCode::End => ValueKey::End,
        _ => return None,
    })
}

/// Whether `event` opens the text of a resting row: Enter or F2 pressed
/// without a modifier.
pub(crate) fn opens_text(keys: &KeyboardState, event: KeyEvent) -> bool {
    opens_text_with(
        keys.control_key(event),
        event.transition,
        keys.chord_modifiers(event),
    )
}
/// [`opens_text`] for a key and modifiers already read from the keyboard.
pub(crate) fn opens_text_with(
    control: KeyCode,
    transition: KeyTransition,
    modifiers: Modifiers,
) -> bool {
    transition == KeyTransition::Pressed
        && modifiers == Modifiers::default()
        && matches!(control, KeyCode::Enter | KeyCode::F2)
}

/// `event` with the key its layout gives it instead of the physical one, for
/// editing and command keys.
pub(crate) fn layout_event(keys: &KeyboardState, event: KeyEvent) -> KeyEvent {
    KeyEvent {
        code: keys.control_key(event),
        ..event
    }
}

/// What a key completes in a host's edit, which the editor taking part in it
/// keeps from the host's own bindings: Escape, and Enter and Tab without a
/// command modifier.
pub(crate) fn completes(code: KeyCode, modifiers: Modifiers) -> Option<EditorTrigger> {
    match code {
        KeyCode::Escape => Some(EditorTrigger::Escape),
        KeyCode::Enter if plain_or_shift(modifiers) => Some(EditorTrigger::Enter),
        KeyCode::Tab if plain_or_shift(modifiers) => Some(EditorTrigger::Tab {
            direction: if modifiers.shift {
                FocusDirection::Backward
            } else {
                FocusDirection::Forward
            },
        }),
        _ => None,
    }
}

/// Whether an input is plain or has Shift alone, which refines it: a finer
/// step, a longer selection, the other direction. Control, Alt and Super
/// chords have meanings of their own.
pub(crate) fn plain_or_shift(modifiers: Modifiers) -> bool {
    !modifiers.control && !modifiers.alt && !modifiers.super_key
}

/// The index one place after or before `current` in a short closed set of
/// `len` items, wrapping past either end. `len` must not be zero.
pub(crate) fn wrapping_step(current: usize, len: usize, forward: bool) -> usize {
    if forward {
        (current + 1) % len
    } else {
        (current + len - 1) % len
    }
}

/// A key that moves the active item of a set: an arrow along it, Home or End.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SetKey {
    Step { forward: bool },
    End { last: bool },
}
impl SetKey {
    /// What `event` means to a set that runs along each of `axes`. A modified
    /// key means nothing to it: those are left to command bindings.
    pub(crate) fn of(axes: &[Axis], keys: &KeyboardState, event: KeyEvent) -> Option<Self> {
        if keys.chord_modifiers(event) != Modifiers::default() {
            return None;
        }
        match keys.control_key(event) {
            KeyCode::Home => Some(Self::End { last: false }),
            KeyCode::End => Some(Self::End { last: true }),
            code => {
                let forward = axes.iter().find_map(|axis| axis.arrow(code))?;
                Some(Self::Step { forward })
            }
        }
    }
    /// The item among `len` the key leads to from `current`: the nearest one
    /// `allowed` that way, wrapping past either end and at last `current`
    /// itself, or the outermost one.
    pub(crate) fn lead(
        self,
        current: usize,
        len: usize,
        allowed: impl Fn(usize) -> bool,
    ) -> Option<usize> {
        let (mut at, forward) = match self {
            Self::Step { forward } => (current, forward),
            Self::End { last: false } => (len.saturating_sub(1), true),
            Self::End { last: true } => (0, false),
        };
        (0..len).find_map(|_| {
            at = wrapping_step(at, len, forward);
            allowed(at).then_some(at)
        })
    }
}

/// Whether `modifiers` are Alt alone, the documented reorder chord of lists,
/// trees, tables and tabs.
pub(crate) fn alt_only(modifiers: Modifiers) -> bool {
    modifiers.alt && !modifiers.shift && !modifiers.control && !modifiers.super_key
}

/// Whether `code` is one of the keys [`pert_ui_runtime::ActivationState::keyboard`] handles.
pub(crate) fn activation_key(code: KeyCode) -> bool {
    matches!(code, KeyCode::Enter | KeyCode::Space | KeyCode::Escape)
}

#[cfg(test)]
mod tests;
