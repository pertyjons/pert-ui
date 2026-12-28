//! Reads the names of keys and chords.

use pert_ui::{CommandKey, KeyCode, Modifiers};
use serde::Deserialize as _;

/// A key with the modifiers that are held for it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Key {
    pub(crate) code: KeyCode,
    pub(crate) key: CommandKey,
    pub(crate) modifiers: Modifiers,
}

/// The modifier `name` means, added to `modifiers`.
fn add_modifier(modifiers: &mut Modifiers, name: &str) -> Option<()> {
    let held = match name.to_ascii_lowercase().as_str() {
        "ctrl" | "control" => &mut modifiers.control,
        "alt" | "option" => &mut modifiers.alt,
        "shift" => &mut modifiers.shift,
        "super" | "cmd" | "meta" => &mut modifiers.super_key,
        "primary" if Modifiers::PRIMARY.super_key => &mut modifiers.super_key,
        "primary" => &mut modifiers.control,
        _ => return None,
    };
    // A modifier given twice is a mistake.
    (!std::mem::replace(held, true)).then_some(())
}

/// Reads modifiers such as `Ctrl+Shift`.
pub(crate) fn modifiers(names: &str) -> Option<Modifiers> {
    let mut modifiers = Modifiers::default();
    for name in names.split('+') {
        add_modifier(&mut modifiers, name.trim())?;
    }
    Some(modifiers)
}

/// A key that stays down, and what it means.
pub(crate) type HeldKey = (KeyCode, CommandKey);

pub(super) fn modifiers_of(keys: impl Iterator<Item = KeyCode>) -> Modifiers {
    let mut held = Modifiers::default();
    for key in keys {
        match key {
            KeyCode::ControlLeft | KeyCode::ControlRight => held.control = true,
            KeyCode::AltLeft | KeyCode::AltRight => held.alt = true,
            KeyCode::ShiftLeft | KeyCode::ShiftRight => held.shift = true,
            KeyCode::SuperLeft | KeyCode::SuperRight => held.super_key = true,
            _ => {}
        }
    }
    held
}

pub(super) fn is_modifier(key: KeyCode) -> bool {
    modifiers_of(std::iter::once(key)) != Modifiers::default()
}

/// The keys that are pressed for `modifiers`.
pub(super) fn modifier_keys(modifiers: Modifiers) -> impl Iterator<Item = HeldKey> {
    let keys = [
        (modifiers.control, KeyCode::ControlLeft),
        (modifiers.alt, KeyCode::AltLeft),
        (modifiers.shift, KeyCode::ShiftLeft),
        (modifiers.super_key, KeyCode::SuperLeft),
    ];
    let wanted = keys.into_iter().filter(|(wanted, _)| *wanted);
    wanted.map(|(_, code)| (code, CommandKey::Named(code)))
}

/// Reads what to hold: modifiers such as `Ctrl+Shift`, or one key.
pub(crate) fn held_keys(names: &str) -> Option<Vec<HeldKey>> {
    if let Some(modifiers) = modifiers(names) {
        return Some(modifier_keys(modifiers).collect());
    }
    let key = Key::read(names).filter(|key| key.modifiers == Modifiers::default())?;
    Some(vec![(key.code, key.key)])
}

impl Key {
    /// Reads a key such as `Enter`, `Ctrl+S` or `Shift+ArrowUp`.
    pub(crate) fn read(chord: &str) -> Option<Self> {
        let chord = chord.trim();
        // The key `+` is written as itself, as in `Ctrl++`.
        let (names, key) = match chord.strip_suffix('+') {
            Some("") => (None, "+"),
            Some(rest) => (Some(rest.strip_suffix('+')?), "+"),
            None => match chord.rsplit_once('+') {
                Some((names, key)) => (Some(names), key.trim()),
                None => (None, chord),
            },
        };
        let modifiers = names.map_or(Some(Modifiers::default()), modifiers)?;
        let (code, key) = identify(key)?;
        Some(Self {
            code,
            key,
            modifiers,
        })
    }
}

/// The physical key and the meaning of `name`. A character is where a US
/// keyboard has it; components look at its meaning.
fn identify(name: &str) -> Option<(KeyCode, CommandKey)> {
    let mut characters = name.chars();
    if let (Some(character), None) = (characters.next(), characters.next()) {
        let character = character.to_ascii_lowercase();
        let code = match character {
            'a'..='z' => named(&format!("Key{}", character.to_ascii_uppercase()))?,
            '0'..='9' => named(&format!("Digit{character}"))?,
            '-' => KeyCode::Minus,
            '=' | '+' => KeyCode::Equal,
            '[' => KeyCode::BracketLeft,
            ']' => KeyCode::BracketRight,
            '\\' => KeyCode::Backslash,
            ';' => KeyCode::Semicolon,
            '\'' => KeyCode::Quote,
            '`' => KeyCode::Backquote,
            ',' => KeyCode::Comma,
            '.' => KeyCode::Period,
            '/' => KeyCode::Slash,
            _ => return None,
        };
        return Some((code, CommandKey::Character(character)));
    }
    let code = match name {
        "Esc" => KeyCode::Escape,
        "Up" => KeyCode::ArrowUp,
        "Down" => KeyCode::ArrowDown,
        "Left" => KeyCode::ArrowLeft,
        "Right" => KeyCode::ArrowRight,
        // Written as the characters they stand for.
        _ if name.starts_with("Key") || name.starts_with("Digit") => return None,
        _ => named(name)?,
    };
    Some((code, CommandKey::Named(code)))
}

fn named(name: &str) -> Option<KeyCode> {
    let name: serde::de::value::StrDeserializer<'_, serde::de::value::Error> =
        serde::de::IntoDeserializer::into_deserializer(name);
    KeyCode::deserialize(name).ok()
}

#[cfg(test)]
mod tests;
