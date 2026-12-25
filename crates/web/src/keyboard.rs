//! Browser `KeyboardEvent` translation to `pert-ui` physical keys, command keys
//! and admitted text.

use pert_ui::host::{CommandKey, CommandKeyInput, KeyAction, KeyCode, KeyDispatch, Modifiers};

/// Detects whether the browser is running on macOS so `Cmd` (`metaKey`) can be
/// mapped to `pert-ui`'s `Modifiers::PRIMARY` (`Control` on `wasm32`).
pub(crate) fn is_macos_browser(window: &web_sys::Window) -> bool {
    let navigator = window.navigator();
    if let Ok(platform) = navigator.platform()
        && platform.to_ascii_lowercase().contains("mac")
    {
        return true;
    }
    navigator
        .user_agent()
        .is_ok_and(|ua| ua.contains("Macintosh") || ua.contains("Mac OS X"))
}

/// Extracts `pert-ui` modifier state from a DOM keyboard event.
///
/// On macOS browsers, `Cmd` (`metaKey`) maps to `control` (which is
/// `Modifiers::PRIMARY` on `wasm32`) and physical `Control` maps to
/// `super_key`, keeping `Cmd` and `Ctrl` distinct while matching macOS
/// shortcut expectations (`Cmd+C`, `Cmd+V`, `Cmd+K`, `Cmd+Z`).
pub(crate) fn modifiers(event: &web_sys::KeyboardEvent, is_mac: bool) -> Modifiers {
    Modifiers {
        shift: event.shift_key(),
        control: if is_mac {
            event.meta_key()
        } else {
            event.ctrl_key()
        },
        alt: event.alt_key(),
        super_key: if is_mac {
            event.ctrl_key()
        } else {
            event.meta_key()
        },
    }
}

/// Extracts `pert-ui` modifier state from a DOM pointer or mouse event.
pub(crate) fn pointer_modifiers(event: &web_sys::MouseEvent, is_mac: bool) -> Modifiers {
    Modifiers {
        shift: event.shift_key(),
        control: if is_mac {
            event.meta_key()
        } else {
            event.ctrl_key()
        },
        alt: event.alt_key(),
        super_key: if is_mac {
            event.ctrl_key()
        } else {
            event.meta_key()
        },
    }
}

/// Whether `event` is the platform's primary paste chord (`Cmd+V` on macOS,
/// `Ctrl+V` elsewhere), which is handled through the browser's `paste` event
/// so external system clipboard contents are admitted.
pub(crate) fn is_primary_paste(event: &web_sys::KeyboardEvent, is_mac: bool) -> bool {
    let primary = if is_mac {
        event.meta_key() && !event.ctrl_key()
    } else {
        event.ctrl_key() && !event.meta_key()
    };
    primary && !event.alt_key() && !event.shift_key() && event.key().eq_ignore_ascii_case("v")
}

/// Translates a DOM `KeyboardEvent.code` physical key identifier.
pub(crate) fn translate_code(code: &str) -> KeyCode {
    match code {
        "KeyA" => KeyCode::KeyA,
        "KeyB" => KeyCode::KeyB,
        "KeyC" => KeyCode::KeyC,
        "KeyD" => KeyCode::KeyD,
        "KeyE" => KeyCode::KeyE,
        "KeyF" => KeyCode::KeyF,
        "KeyG" => KeyCode::KeyG,
        "KeyH" => KeyCode::KeyH,
        "KeyI" => KeyCode::KeyI,
        "KeyJ" => KeyCode::KeyJ,
        "KeyK" => KeyCode::KeyK,
        "KeyL" => KeyCode::KeyL,
        "KeyM" => KeyCode::KeyM,
        "KeyN" => KeyCode::KeyN,
        "KeyO" => KeyCode::KeyO,
        "KeyP" => KeyCode::KeyP,
        "KeyQ" => KeyCode::KeyQ,
        "KeyR" => KeyCode::KeyR,
        "KeyS" => KeyCode::KeyS,
        "KeyT" => KeyCode::KeyT,
        "KeyU" => KeyCode::KeyU,
        "KeyV" => KeyCode::KeyV,
        "KeyW" => KeyCode::KeyW,
        "KeyX" => KeyCode::KeyX,
        "KeyY" => KeyCode::KeyY,
        "KeyZ" => KeyCode::KeyZ,
        "Digit0" => KeyCode::Digit0,
        "Digit1" => KeyCode::Digit1,
        "Digit2" => KeyCode::Digit2,
        "Digit3" => KeyCode::Digit3,
        "Digit4" => KeyCode::Digit4,
        "Digit5" => KeyCode::Digit5,
        "Digit6" => KeyCode::Digit6,
        "Digit7" => KeyCode::Digit7,
        "Digit8" => KeyCode::Digit8,
        "Digit9" => KeyCode::Digit9,
        "F1" => KeyCode::F1,
        "F2" => KeyCode::F2,
        "F3" => KeyCode::F3,
        "F4" => KeyCode::F4,
        "F5" => KeyCode::F5,
        "F6" => KeyCode::F6,
        "F7" => KeyCode::F7,
        "F8" => KeyCode::F8,
        "F9" => KeyCode::F9,
        "F10" => KeyCode::F10,
        "F11" => KeyCode::F11,
        "F12" => KeyCode::F12,
        "Escape" => KeyCode::Escape,
        "Enter" => KeyCode::Enter,
        "Tab" => KeyCode::Tab,
        "Space" => KeyCode::Space,
        "Backspace" => KeyCode::Backspace,
        "Delete" => KeyCode::Delete,
        "Insert" => KeyCode::Insert,
        "Home" => KeyCode::Home,
        "End" => KeyCode::End,
        "PageUp" => KeyCode::PageUp,
        "PageDown" => KeyCode::PageDown,
        "ArrowLeft" => KeyCode::ArrowLeft,
        "ArrowRight" => KeyCode::ArrowRight,
        "ArrowUp" => KeyCode::ArrowUp,
        "ArrowDown" => KeyCode::ArrowDown,
        "ShiftLeft" => KeyCode::ShiftLeft,
        "ShiftRight" => KeyCode::ShiftRight,
        "ControlLeft" => KeyCode::ControlLeft,
        "ControlRight" => KeyCode::ControlRight,
        "AltLeft" => KeyCode::AltLeft,
        "AltRight" => KeyCode::AltRight,
        "MetaLeft" | "OSLeft" => KeyCode::SuperLeft,
        "MetaRight" | "OSRight" => KeyCode::SuperRight,
        "CapsLock" => KeyCode::CapsLock,
        "Minus" => KeyCode::Minus,
        "Equal" => KeyCode::Equal,
        "BracketLeft" => KeyCode::BracketLeft,
        "BracketRight" => KeyCode::BracketRight,
        "Backslash" => KeyCode::Backslash,
        "IntlBackslash" => KeyCode::IntlBackslash,
        "ContextMenu" => KeyCode::ContextMenu,
        "Semicolon" => KeyCode::Semicolon,
        "Quote" => KeyCode::Quote,
        "Backquote" => KeyCode::Backquote,
        "Comma" => KeyCode::Comma,
        "Period" => KeyCode::Period,
        "Slash" => KeyCode::Slash,
        other => {
            // Deterministic opaque native code for unmapped physical keys (such as Numpad*).
            let mut hash: u32 = 2_166_136_261;
            for byte in other.as_bytes() {
                hash ^= u32::from(*byte);
                hash = hash.wrapping_mul(16_777_619);
            }
            KeyCode::Native(0x8000_0000 | (hash & 0x7fff_ffff))
        }
    }
}

/// Translates a DOM `KeyboardEvent.key` logical value into a [`CommandKey`].
pub(crate) fn translate_logical(key: &str) -> Option<CommandKey> {
    if let Some(named) = match key {
        "Enter" => Some(KeyCode::Enter),
        "Tab" => Some(KeyCode::Tab),
        " " => Some(KeyCode::Space),
        "Escape" => Some(KeyCode::Escape),
        "Backspace" => Some(KeyCode::Backspace),
        "Delete" => Some(KeyCode::Delete),
        "Insert" => Some(KeyCode::Insert),
        "ContextMenu" => Some(KeyCode::ContextMenu),
        "ArrowLeft" => Some(KeyCode::ArrowLeft),
        "ArrowRight" => Some(KeyCode::ArrowRight),
        "ArrowUp" => Some(KeyCode::ArrowUp),
        "ArrowDown" => Some(KeyCode::ArrowDown),
        "Home" => Some(KeyCode::Home),
        "End" => Some(KeyCode::End),
        "PageUp" => Some(KeyCode::PageUp),
        "PageDown" => Some(KeyCode::PageDown),
        "F1" => Some(KeyCode::F1),
        "F2" => Some(KeyCode::F2),
        "F3" => Some(KeyCode::F3),
        "F4" => Some(KeyCode::F4),
        "F5" => Some(KeyCode::F5),
        "F6" => Some(KeyCode::F6),
        "F7" => Some(KeyCode::F7),
        "F8" => Some(KeyCode::F8),
        "F9" => Some(KeyCode::F9),
        "F10" => Some(KeyCode::F10),
        "F11" => Some(KeyCode::F11),
        "F12" => Some(KeyCode::F12),
        _ => None,
    } {
        return Some(CommandKey::Named(named));
    }
    let mut chars = key.chars();
    if let (Some(ch), None) = (chars.next(), chars.next()) {
        return Some(CommandKey::Character(ch));
    }
    None
}

/// Printable text carried by a DOM `KeyboardEvent.key`, if any.
fn printable_key_text(key: &str) -> Option<&str> {
    let mut chars = key.chars();
    let ch = chars.next()?;
    if chars.next().is_none() && !ch.is_control() {
        Some(key)
    } else {
        None
    }
}

/// The character `ch`'s key types without Shift, which browsers do not report.
/// The digit row carries its digit on every layout that types another
/// character with Shift, but not where Shift types the digit (French); other
/// keys are known only where they type what a US layout does.
fn unshifted(code: &str, ch: char, shift: bool) -> char {
    if !shift || ch.is_ascii_digit() {
        return ch.to_ascii_lowercase();
    }
    if let Some(digit) = code.strip_prefix("Digit").and_then(|d| d.chars().next()) {
        return digit;
    }
    match (code, ch) {
        ("Minus", '_') => '-',
        ("Equal", '+') => '=',
        ("BracketLeft", '{') => '[',
        ("BracketRight", '}') => ']',
        ("Backslash", '|') => '\\',
        ("Semicolon", ':') => ';',
        ("Quote", '"') => '\'',
        ("Backquote", '~') => '`',
        ("Comma", '<') => ',',
        ("Period", '>') => '.',
        ("Slash", '?') => '/',
        _ => ch.to_ascii_lowercase(),
    }
}

/// Whether the browser may insert `event`'s own character into a focused text
/// element, so that an `input` event follows.
pub(crate) fn types_text(event: &web_sys::KeyboardEvent, modifiers: Modifiers) -> bool {
    printable_key_text(&event.key()).is_some()
        && !event.is_composing()
        && !modifiers.super_key
        && (!modifiers.control || modifiers.alt)
}

/// Builds a [`CommandKeyInput`] from a DOM keyboard event.
pub(crate) fn command_input(
    event: &web_sys::KeyboardEvent,
    action: KeyAction,
    modifiers: Modifiers,
    ime_composing: bool,
) -> CommandKeyInput {
    let code = event.code();
    let key = event.key();
    let text = printable_key_text(&key);
    let has_text = text.is_some();
    let logical = translate_logical(&key);
    // Unshifted base character for common command shortcuts (e.g. Shift+Ctrl+P).
    let base = match logical {
        Some(CommandKey::Character(ch)) => {
            Some(CommandKey::Character(unshifted(&code, ch, modifiers.shift)))
        }
        other => other,
    };
    let composing = ime_composing
        || event.is_composing()
        || key == "Dead"
        || key == "Process"
        || (modifiers.control && modifiers.alt && has_text);
    CommandKeyInput {
        physical: translate_code(&code),
        action,
        base,
        logical,
        has_text,
        composing,
    }
}

/// Returns committed text to pass to `Runtime::text_input`, if admitted.
pub(crate) fn admitted_text(
    dispatch: &KeyDispatch,
    pressed: bool,
    ime_composing: bool,
    event: &web_sys::KeyboardEvent,
) -> Option<String> {
    if !dispatch.deliver_text || !pressed || ime_composing || event.is_composing() {
        return None;
    }
    let key = event.key();
    let text = printable_key_text(&key)?;
    Some(text.to_owned())
}

/// Whether the browser's default action should be suppressed for `event` so
/// `pert-ui` owns keyboard navigation and shortcuts without blocking browser
/// reload, tab management or developer tools.
pub(crate) fn should_prevent_default(event: &web_sys::KeyboardEvent, is_mac: bool) -> bool {
    let key = event.key();
    // Always leave reload and DevTools to the browser.
    if key == "F5" || key == "F12" {
        return false;
    }
    let primary = if is_mac {
        event.meta_key()
    } else {
        event.ctrl_key()
    };
    if primary {
        let lower = key.to_ascii_lowercase();
        // Leave reload, close-tab, new-tab, quit and DevTools to the browser.
        if matches!(lower.as_str(), "r" | "w" | "t" | "q" | "l")
            || ((event.shift_key() || event.alt_key()) && lower == "i")
        {
            return false;
        }
        // Leave paste (`v`) to the browser so the DOM `paste` event delivers
        // external system clipboard contents before dispatching `Primary+V`.
        return matches!(
            lower.as_str(),
            "a" | "b"
                | "c"
                | "d"
                | "f"
                | "k"
                | "p"
                | "x"
                | "y"
                | "z"
                | "+"
                | "-"
                | "="
                | "0"
                | "["
                | "]"
        );
    }
    // Keep browser navigation from leaving the page on Alt+Left / Alt+Right.
    if event.alt_key() && matches!(key.as_str(), "ArrowLeft" | "ArrowRight") {
        return true;
    }
    if event.meta_key() || event.ctrl_key() {
        return false;
    }
    matches!(
        key.as_str(),
        "Tab"
            | " "
            | "Backspace"
            | "ArrowUp"
            | "ArrowDown"
            | "ArrowLeft"
            | "ArrowRight"
            | "Home"
            | "End"
            | "PageUp"
            | "PageDown"
            | "F10"
            | "ContextMenu"
    )
}
