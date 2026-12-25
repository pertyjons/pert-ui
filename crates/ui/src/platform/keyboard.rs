//! Native keyboard translation and the text-admission rule of the native `App`.
use crate::{CommandKey, CommandKeyInput, KeyAction, KeyCode, KeyDispatch, Modifiers};
use winit::keyboard::{Key, KeyCode as Native, NamedKey, NativeKeyCode, PhysicalKey};

/// Translates physical identity without layout-dependent aliases.
///
/// Numpad keys retain distinct opaque native codes regardless of NumLock.
/// Their named control meaning is supplied separately through CommandKeyInput;
/// KeyboardState captures that meaning for the physical press/release lifecycle.
/// Keys without a portable physical name use platform-scoped native codes,
/// which must not be persisted.
pub(super) fn translate(key: PhysicalKey, _logical: &Key) -> KeyCode {
    match key {
        PhysicalKey::Code(code) => match code {
            Native::KeyA => KeyCode::KeyA,
            Native::KeyB => KeyCode::KeyB,
            Native::KeyC => KeyCode::KeyC,
            Native::KeyD => KeyCode::KeyD,
            Native::KeyE => KeyCode::KeyE,
            Native::KeyF => KeyCode::KeyF,
            Native::KeyG => KeyCode::KeyG,
            Native::KeyH => KeyCode::KeyH,
            Native::KeyI => KeyCode::KeyI,
            Native::KeyJ => KeyCode::KeyJ,
            Native::KeyK => KeyCode::KeyK,
            Native::KeyL => KeyCode::KeyL,
            Native::KeyM => KeyCode::KeyM,
            Native::KeyN => KeyCode::KeyN,
            Native::KeyO => KeyCode::KeyO,
            Native::KeyP => KeyCode::KeyP,
            Native::KeyQ => KeyCode::KeyQ,
            Native::KeyR => KeyCode::KeyR,
            Native::KeyS => KeyCode::KeyS,
            Native::KeyT => KeyCode::KeyT,
            Native::KeyU => KeyCode::KeyU,
            Native::KeyV => KeyCode::KeyV,
            Native::KeyW => KeyCode::KeyW,
            Native::KeyX => KeyCode::KeyX,
            Native::KeyY => KeyCode::KeyY,
            Native::KeyZ => KeyCode::KeyZ,
            Native::Digit0 => KeyCode::Digit0,
            Native::Digit1 => KeyCode::Digit1,
            Native::Digit2 => KeyCode::Digit2,
            Native::Digit3 => KeyCode::Digit3,
            Native::Digit4 => KeyCode::Digit4,
            Native::Digit5 => KeyCode::Digit5,
            Native::Digit6 => KeyCode::Digit6,
            Native::Digit7 => KeyCode::Digit7,
            Native::Digit8 => KeyCode::Digit8,
            Native::Digit9 => KeyCode::Digit9,
            Native::F1 => KeyCode::F1,
            Native::F2 => KeyCode::F2,
            Native::F3 => KeyCode::F3,
            Native::F4 => KeyCode::F4,
            Native::F5 => KeyCode::F5,
            Native::F6 => KeyCode::F6,
            Native::F7 => KeyCode::F7,
            Native::F8 => KeyCode::F8,
            Native::F9 => KeyCode::F9,
            Native::F10 => KeyCode::F10,
            Native::F11 => KeyCode::F11,
            Native::F12 => KeyCode::F12,
            Native::Escape => KeyCode::Escape,
            Native::Enter => KeyCode::Enter,
            Native::Tab => KeyCode::Tab,
            Native::Space => KeyCode::Space,
            Native::Backspace => KeyCode::Backspace,
            Native::Delete => KeyCode::Delete,
            Native::Insert => KeyCode::Insert,
            Native::Home => KeyCode::Home,
            Native::End => KeyCode::End,
            Native::PageUp => KeyCode::PageUp,
            Native::PageDown => KeyCode::PageDown,
            Native::ArrowLeft => KeyCode::ArrowLeft,
            Native::ArrowRight => KeyCode::ArrowRight,
            Native::ArrowUp => KeyCode::ArrowUp,
            Native::ArrowDown => KeyCode::ArrowDown,
            Native::ShiftLeft => KeyCode::ShiftLeft,
            Native::ShiftRight => KeyCode::ShiftRight,
            Native::ControlLeft => KeyCode::ControlLeft,
            Native::ControlRight => KeyCode::ControlRight,
            Native::AltLeft => KeyCode::AltLeft,
            Native::AltRight => KeyCode::AltRight,
            Native::SuperLeft => KeyCode::SuperLeft,
            Native::SuperRight => KeyCode::SuperRight,
            Native::CapsLock => KeyCode::CapsLock,
            Native::Minus => KeyCode::Minus,
            Native::Equal => KeyCode::Equal,
            Native::BracketLeft => KeyCode::BracketLeft,
            Native::BracketRight => KeyCode::BracketRight,
            Native::Backslash => KeyCode::Backslash,
            Native::IntlBackslash => KeyCode::IntlBackslash,
            Native::ContextMenu => KeyCode::ContextMenu,
            Native::Semicolon => KeyCode::Semicolon,
            Native::Quote => KeyCode::Quote,
            Native::Backquote => KeyCode::Backquote,
            Native::Comma => KeyCode::Comma,
            Native::Period => KeyCode::Period,
            Native::Slash => KeyCode::Slash,
            other => KeyCode::Native(0x8000_0000 | other as u32),
        },
        PhysicalKey::Unidentified(code) => KeyCode::Native(match code {
            NativeKeyCode::Android(code) | NativeKeyCode::Xkb(code) => code,
            NativeKeyCode::MacOS(code) | NativeKeyCode::Windows(code) => u32::from(code),
            NativeKeyCode::Unidentified => 0,
        }),
    }
}

/// The layout identity of a logical key for command chords, or `None` for a
/// key with no single character or portable name.
pub(super) fn logical(key: &Key) -> Option<CommandKey> {
    match key {
        Key::Character(text) => {
            let mut chars = text.chars();
            let value = chars.next()?;
            if chars.next().is_none() {
                Some(CommandKey::Character(value))
            } else {
                None
            }
        }
        Key::Named(key) => Some(CommandKey::Named(match key {
            NamedKey::Enter => KeyCode::Enter,
            NamedKey::Tab => KeyCode::Tab,
            NamedKey::Space => KeyCode::Space,
            NamedKey::Escape => KeyCode::Escape,
            NamedKey::Backspace => KeyCode::Backspace,
            NamedKey::Delete => KeyCode::Delete,
            NamedKey::Insert => KeyCode::Insert,
            NamedKey::ContextMenu => KeyCode::ContextMenu,
            NamedKey::ArrowLeft => KeyCode::ArrowLeft,
            NamedKey::ArrowRight => KeyCode::ArrowRight,
            NamedKey::ArrowUp => KeyCode::ArrowUp,
            NamedKey::ArrowDown => KeyCode::ArrowDown,
            NamedKey::Home => KeyCode::Home,
            NamedKey::End => KeyCode::End,
            NamedKey::PageUp => KeyCode::PageUp,
            NamedKey::PageDown => KeyCode::PageDown,
            NamedKey::F1 => KeyCode::F1,
            NamedKey::F2 => KeyCode::F2,
            NamedKey::F3 => KeyCode::F3,
            NamedKey::F4 => KeyCode::F4,
            NamedKey::F5 => KeyCode::F5,
            NamedKey::F6 => KeyCode::F6,
            NamedKey::F7 => KeyCode::F7,
            NamedKey::F8 => KeyCode::F8,
            NamedKey::F9 => KeyCode::F9,
            NamedKey::F10 => KeyCode::F10,
            NamedKey::F11 => KeyCode::F11,
            NamedKey::F12 => KeyCode::F12,
            _ => return None,
        })),
        _ => None,
    }
}

/// Whether key text is printable at all: it holds a character that is not a
/// control character. Enter's `"\r"` or Backspace's `"\u{8}"` are not text.
fn printable(text: Option<&str>) -> bool {
    text.is_some_and(|text| text.chars().any(|c| !c.is_control()))
}

/// The routing input for one native key event.
///
/// `composing` is set while the IME composes, for a dead key, and for text
/// typed with Control and Alt together (AltGr on Windows), so that text takes
/// precedence over command chords.
pub(super) fn command_input(
    physical: PhysicalKey,
    action: KeyAction,
    base: &Key,
    logical_key: &Key,
    text: Option<&str>,
    ime_composing: bool,
    modifiers: Modifiers,
) -> CommandKeyInput {
    let has_text = printable(text);
    CommandKeyInput {
        physical: translate(physical, logical_key),
        action,
        base: logical(base),
        logical: logical(logical_key),
        has_text,
        composing: ime_composing
            || matches!(logical_key, Key::Dead(_))
            || modifiers.control && modifiers.alt && has_text,
    }
}

/// The text a native key press inserts after routing, or `None`.
///
/// The runtime's [`KeyDispatch::deliver_text`] already covers routing and the
/// modifier rule. The host adds what only it knows: text is inserted on a
/// press or repeat, never while the IME composes (the IME commits that text
/// itself), and control characters are removed from it; text that is empty
/// afterwards inserts nothing.
pub(super) fn admitted_text(
    dispatch: &KeyDispatch,
    pressed: bool,
    ime_composing: bool,
    text: Option<&str>,
) -> Option<String> {
    if !dispatch.deliver_text || !pressed || ime_composing {
        return None;
    }
    let text: String = text?.chars().filter(|c| !c.is_control()).collect();
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests;
