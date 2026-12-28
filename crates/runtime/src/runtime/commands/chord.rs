//! Key chords and the native key events that match them.

use super::*;
use crate::{KeyAction, KeyCode, KeyEvent, KeyTransition, Modifiers};

/// Layout-aware command identity, independent of committed text.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum CommandKey {
    /// Modifier-free layout character. ASCII letters compare case-insensitively;
    /// punctuation and non-ASCII characters compare exactly.
    Character(char),
    /// Named key such as Enter, Delete or an arrow; no letter-position inference.
    Named(KeyCode),
}

impl CommandKey {
    fn normalized(self) -> Self {
        match self {
            Self::Character(c) => Self::Character(c.to_ascii_lowercase()),
            key => key,
        }
    }
}

/// Key and exact modifier requirements. Primary means Command on macOS and
/// Control elsewhere. Physical fallback is explicit and only used when no logical
/// identity is available; it never runs alongside a logical match.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[must_use]
pub struct KeyChord {
    key: CommandKey,
    modifiers: Modifiers,
    fallback: Option<KeyCode>,
}

impl KeyChord {
    /// Creates an exact chord using modifier-free layout identity.
    ///
    /// The chord matches only `modifiers`: set the [`Modifiers`] fields it
    /// needs and leave the rest at their defaults. `control` and `alt` are
    /// those keys on every platform; [`Self::primary`] instead takes the
    /// platform's primary modifier. ASCII letters match in either case;
    /// other characters compare exactly.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::prelude::*;
    /// use pert_ui::testing::Driver;
    ///
    /// // Control+Alt+K on every platform, and Alt+Delete.
    /// let control_alt = Modifiers { control: true, alt: true, ..Modifiers::default() };
    /// let alt = Modifiers { alt: true, ..Modifiers::default() };
    /// let insert = KeyChord::new(CommandKey::Character('K'), control_alt);
    /// let remove = KeyChord::new(CommandKey::Named(KeyCode::Delete), alt);
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let runs = ui.signal(0);
    /// let counter = runs.clone();
    /// ui.register_command("Insert link", CommandScope::Application, vec![insert, remove],
    ///     move |_, _| counter.update(|n| *n += 1))?;
    /// let mut driver = Driver::new(&mut ui);
    /// driver.chord(KeyChord::new(CommandKey::Character('k'), control_alt), KeyCode::KeyK)?;
    /// driver.chord(remove, KeyCode::Delete)?;
    /// assert_eq!(runs.get()?, 2);
    /// // Exact: an extra Shift is another chord.
    /// let shifted = Modifiers { shift: true, ..control_alt };
    /// driver.chord(KeyChord::new(CommandKey::Character('k'), shifted), KeyCode::KeyK)?;
    /// assert_eq!(runs.get()?, 2);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn new(key: CommandKey, modifiers: Modifiers) -> Self {
        Self {
            key: key.normalized(),
            modifiers,
            fallback: None,
        }
    }
    /// One named key without modifiers, such as Space for a transport or
    /// Delete for a selection: `KeyChord::new(CommandKey::Named(key),
    /// Modifiers::default())`.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{CommandKey, KeyChord, KeyCode, Modifiers};
    /// assert_eq!(
    ///     KeyChord::named(KeyCode::Space),
    ///     KeyChord::new(CommandKey::Named(KeyCode::Space), Modifiers::default()),
    /// );
    /// ```
    pub fn named(key: KeyCode) -> Self {
        Self::new(CommandKey::Named(key), Modifiers::default())
    }
    /// A conventional primary-modifier letter chord.
    pub fn primary(letter: char) -> Self {
        Self::new(CommandKey::Character(letter), Modifiers::PRIMARY)
    }
    /// Adds Shift to the exact modifiers; useful for redo and command aliases.
    pub fn shifted(mut self) -> Self {
        self.modifiers.shift = true;
        self
    }
    /// The platform's conventional chord for going back in a navigation
    /// history: Cmd+[ on macOS and Alt+Left elsewhere, as browsers use. Register
    /// it on the application's own back command; see
    /// `HistoryNavigator`.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{CommandKey, KeyChord, KeyCode};
    /// let back = KeyChord::navigate_back();
    /// if cfg!(target_os = "macos") {
    ///     assert_eq!(back.key(), CommandKey::Character('['));
    /// } else {
    ///     assert_eq!(back.key(), CommandKey::Named(KeyCode::ArrowLeft));
    ///     assert!(back.modifiers().alt);
    /// }
    /// ```
    pub fn navigate_back() -> Self {
        Self::navigation(true)
    }
    /// The platform's conventional chord for going forward in a navigation
    /// history: Cmd+] on macOS and Alt+Right elsewhere; see
    /// [`Self::navigate_back`].
    pub fn navigate_forward() -> Self {
        Self::navigation(false)
    }
    fn navigation(back: bool) -> Self {
        if cfg!(target_os = "macos") {
            Self::new(
                CommandKey::Character(if back { '[' } else { ']' }),
                Modifiers::PRIMARY,
            )
        } else {
            let alt = Modifiers {
                alt: true,
                ..Modifiers::default()
            };
            let key = if back {
                KeyCode::ArrowLeft
            } else {
                KeyCode::ArrowRight
            };
            Self::new(CommandKey::Named(key), alt)
        }
    }
    /// Enables a physical fallback only for native inputs lacking logical identity.
    pub fn physical_fallback(mut self, key: KeyCode) -> Self {
        self.fallback = Some(key);
        self
    }
    /// The layout identity this chord matches; ASCII letters are lowercase.
    #[must_use]
    pub fn key(self) -> CommandKey {
        self.key
    }
    /// The exact modifiers this chord requires.
    #[must_use]
    pub fn modifiers(self) -> Modifiers {
        self.modifiers
    }
    fn write_label(self, f: &mut std::fmt::Formatter<'_>, apple: bool) -> std::fmt::Result {
        let m = self.modifiers;
        // Each platform lists modifiers in its own conventional order.
        let names: [(bool, &str); 4] = if apple {
            [
                (m.control, "Ctrl"),
                (m.alt, "Option"),
                (m.shift, "Shift"),
                (m.super_key, "Cmd"),
            ]
        } else {
            [
                (m.control, "Ctrl"),
                (m.alt, "Alt"),
                (m.shift, "Shift"),
                (m.super_key, "Super"),
            ]
        };
        for (_, name) in names.iter().filter(|(held, _)| *held) {
            write!(f, "{name}+")?;
        }
        match self.key {
            CommandKey::Character(' ') => f.write_str("Space"),
            CommandKey::Character(c) => write!(f, "{}", c.to_uppercase()),
            CommandKey::Named(code) => f.write_str(&key_name(code, apple)),
        }
    }
}

/// Presents the chord in the running platform's convention: modifier names
/// joined with `+`, then the key, such as `Ctrl+Shift+S`. macOS names Option and
/// Cmd in its own order, as `Ctrl+Option+Shift+Cmd+S`. Letters are uppercase.
/// The names are English words rather than symbols such as ⌘, because not all
/// system or fixed UI fonts carry those glyphs. The physical fallback is not shown.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::{CommandKey, KeyChord, KeyCode, Modifiers};
/// let chord = KeyChord::named(KeyCode::F5);
/// assert_eq!(chord.to_string(), "F5");
/// let shifted = KeyChord::new(CommandKey::Character('z'), Modifiers::default()).shifted();
/// assert_eq!(shifted.to_string(), "Shift+Z");
/// ```
impl std::fmt::Display for KeyChord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.write_label(f, cfg!(target_os = "macos"))
    }
}

/// A readable English name for a physical key in a presented chord.
fn key_name(code: KeyCode, apple: bool) -> String {
    let name = match code {
        KeyCode::KeyA => "A",
        KeyCode::KeyB => "B",
        KeyCode::KeyC => "C",
        KeyCode::KeyD => "D",
        KeyCode::KeyE => "E",
        KeyCode::KeyF => "F",
        KeyCode::KeyG => "G",
        KeyCode::KeyH => "H",
        KeyCode::KeyI => "I",
        KeyCode::KeyJ => "J",
        KeyCode::KeyK => "K",
        KeyCode::KeyL => "L",
        KeyCode::KeyM => "M",
        KeyCode::KeyN => "N",
        KeyCode::KeyO => "O",
        KeyCode::KeyP => "P",
        KeyCode::KeyQ => "Q",
        KeyCode::KeyR => "R",
        KeyCode::KeyS => "S",
        KeyCode::KeyT => "T",
        KeyCode::KeyU => "U",
        KeyCode::KeyV => "V",
        KeyCode::KeyW => "W",
        KeyCode::KeyX => "X",
        KeyCode::KeyY => "Y",
        KeyCode::KeyZ => "Z",
        KeyCode::Digit0 => "0",
        KeyCode::Digit1 => "1",
        KeyCode::Digit2 => "2",
        KeyCode::Digit3 => "3",
        KeyCode::Digit4 => "4",
        KeyCode::Digit5 => "5",
        KeyCode::Digit6 => "6",
        KeyCode::Digit7 => "7",
        KeyCode::Digit8 => "8",
        KeyCode::Digit9 => "9",
        KeyCode::F1 => "F1",
        KeyCode::F2 => "F2",
        KeyCode::F3 => "F3",
        KeyCode::F4 => "F4",
        KeyCode::F5 => "F5",
        KeyCode::F6 => "F6",
        KeyCode::F7 => "F7",
        KeyCode::F8 => "F8",
        KeyCode::F9 => "F9",
        KeyCode::F10 => "F10",
        KeyCode::F11 => "F11",
        KeyCode::F12 => "F12",
        KeyCode::Escape => "Esc",
        KeyCode::Enter => "Enter",
        KeyCode::Tab => "Tab",
        KeyCode::Space => "Space",
        KeyCode::Backspace => "Backspace",
        KeyCode::Delete => "Delete",
        KeyCode::Insert => "Insert",
        KeyCode::Home => "Home",
        KeyCode::End => "End",
        KeyCode::PageUp => "Page Up",
        KeyCode::PageDown => "Page Down",
        KeyCode::ArrowLeft => "Left",
        KeyCode::ArrowRight => "Right",
        KeyCode::ArrowUp => "Up",
        KeyCode::ArrowDown => "Down",
        KeyCode::ShiftLeft | KeyCode::ShiftRight => "Shift",
        KeyCode::ControlLeft | KeyCode::ControlRight => "Ctrl",
        KeyCode::AltLeft | KeyCode::AltRight => {
            if apple {
                "Option"
            } else {
                "Alt"
            }
        }
        KeyCode::SuperLeft | KeyCode::SuperRight => {
            if apple {
                "Cmd"
            } else {
                "Super"
            }
        }
        KeyCode::CapsLock => "Caps Lock",
        KeyCode::Minus => "-",
        KeyCode::Equal => "=",
        KeyCode::BracketLeft => "[",
        KeyCode::BracketRight => "]",
        KeyCode::Backslash => "\\",
        // Its printed legend varies with the layout (`<`, `\` or `|`).
        KeyCode::IntlBackslash => "Intl Backslash",
        KeyCode::Semicolon => ";",
        KeyCode::Quote => "'",
        KeyCode::Backquote => "`",
        KeyCode::Comma => ",",
        KeyCode::Period => ".",
        KeyCode::Slash => "/",
        KeyCode::ContextMenu => "Menu",
        KeyCode::Native(code) => return format!("Key {code:#x}"),
    };
    name.to_owned()
}

impl KeyChord {
    /// Whether one key event could match both chords.
    pub(super) fn overlaps(&self, other: &Self) -> bool {
        self.modifiers == other.modifiers
            && (self.key == other.key || self.fallback.is_some() && self.fallback == other.fallback)
    }
    pub(super) fn matches(self, input: &CommandKeyInput, modifiers: Modifiers) -> bool {
        self.modifiers == modifiers
            && match input.base {
                Some(key) => self.key == key.normalized(),
                None => self.fallback == Some(input.physical),
            }
    }
}

/// Owned native keyboard translation. Text content travels separately to the
/// validated text session; this input only states whether associated text exists.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CommandKeyInput {
    /// Physical position for held state and gesture ownership. Ordinary controls
    /// use [`KeyboardState::control_key`](crate::KeyboardState::control_key)
    /// for its captured named action.
    pub physical: KeyCode,
    /// OS press/repeat/release classification; synthetic transitions are excluded.
    pub action: KeyAction,
    /// Modifier-free layout identity, including Shift/Caps Lock normalization.
    pub base: Option<CommandKey>,
    /// Logical identity with native modifiers applied. For opaque native holds,
    /// runtime editor delivery preserves a press-time named control meaning
    /// through repeat/release; a key pressed as text cannot adopt a named action
    /// midway through its hold. A captured named control also suppresses new
    /// printable text when the logical meaning changes during its hold.
    /// Committed text remains a separate native payload.
    pub logical: Option<CommandKey>,
    /// Associated printable native text: the key's text holds a character that
    /// is not a control character. Routing and modifiers may suppress its
    /// delivery. A held native named control also suppresses text when its
    /// current logical meaning changes; unchanged named Space retains text.
    /// See [`KeyDispatch`].
    pub has_text: bool,
    /// AltGr or dead-key/IME composition requiring text precedence over commands.
    /// The native `App` sets it while its IME composes, for a dead key, and
    /// for printable text typed with Control and Alt held together.
    pub composing: bool,
}

impl CommandKeyInput {
    /// The key as editing sees it, with the named action `control` that a native
    /// key keeps from its press.
    pub(super) fn with_control(mut self, control: KeyCode) -> Self {
        if !matches!(self.physical, KeyCode::Native(_)) {
            return self;
        }
        if control == self.physical {
            // A key pressed as text cannot adopt a named control action
            // when NumLock/layout changes before its matching release.
            let unnamed = |key: &CommandKey| !matches!(key, CommandKey::Named(_));
            self.base = self.base.filter(unnamed);
            self.logical = self.logical.filter(unnamed);
        } else {
            let named = Some(CommandKey::Named(control));
            // A named control held across a NumLock/layout change cannot
            // start inserting the new printable payload. Preserve text
            // for an unchanged named key (for example a native Space).
            self.has_text &= self.logical == named;
            self.base = named;
            self.logical = named;
        }
        self
    }
    /// Constructs a headless layout-aware event with no associated text/composition.
    pub fn new(physical: KeyCode, action: KeyAction, base: CommandKey) -> Self {
        Self {
            physical,
            action,
            base: Some(base),
            logical: Some(base),
            has_text: false,
            composing: false,
        }
    }
    /// Editing-key identity for shared text controls. Layout-aware ASCII editing
    /// letters map to their conventional editing action codes, never to inserted text.
    pub fn editing_event(self, transition: KeyTransition) -> KeyEvent {
        let code = match self.base.map(CommandKey::normalized) {
            Some(CommandKey::Character('a')) => KeyCode::KeyA,
            Some(CommandKey::Character('c')) => KeyCode::KeyC,
            Some(CommandKey::Character('v')) => KeyCode::KeyV,
            Some(CommandKey::Character('x')) => KeyCode::KeyX,
            Some(CommandKey::Character('y')) => KeyCode::KeyY,
            Some(CommandKey::Character('z')) => KeyCode::KeyZ,
            Some(CommandKey::Character(_)) => KeyCode::Native(0),
            Some(CommandKey::Named(key)) => key,
            None => self.physical,
        };
        KeyEvent { code, transition }
    }
}

/// Text-editing phase result for built-in and external editable components.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TextKeyOutcome {
    /// This component has no editing phase; ordinary keyboard dispatch may call it.
    NotAnEditor,
    /// Editing did not claim the chord. Ordinary bubbling starts at its parent,
    /// so an editing action cannot run twice in one routing pass.
    Ignored,
    /// An editing action or reserved editing chord consumed the key and its text.
    Handled,
    /// The editor claims associated native text; commands must not intercept it.
    InsertText,
}

impl Runtime {}

#[cfg(test)]
mod tests;
