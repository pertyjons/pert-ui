use std::collections::BTreeMap;

/// Physical key identity independent of generated text or keyboard layout.
///
/// Letter names describe conventional physical positions, not text input.
/// A platform adapter translates native codes into these owned identifiers.
/// Additional keys use an opaque platform-scoped native code; do not persist it.
///
/// With the `serde` feature it implements `Serialize` and `Deserialize`.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Deserialize, serde::Serialize))]
pub enum KeyCode {
    /// Physical A key.
    KeyA,
    /// Physical B key.
    KeyB,
    /// Physical C key.
    KeyC,
    /// Physical D key.
    KeyD,
    /// Physical E key.
    KeyE,
    /// Physical F key.
    KeyF,
    /// Physical G key.
    KeyG,
    /// Physical H key.
    KeyH,
    /// Physical I key.
    KeyI,
    /// Physical J key.
    KeyJ,
    /// Physical K key.
    KeyK,
    /// Physical L key.
    KeyL,
    /// Physical M key.
    KeyM,
    /// Physical N key.
    KeyN,
    /// Physical O key.
    KeyO,
    /// Physical P key.
    KeyP,
    /// Physical Q key.
    KeyQ,
    /// Physical R key.
    KeyR,
    /// Physical S key.
    KeyS,
    /// Physical T key.
    KeyT,
    /// Physical U key.
    KeyU,
    /// Physical V key.
    KeyV,
    /// Physical W key.
    KeyW,
    /// Physical X key.
    KeyX,
    /// Physical Y key.
    KeyY,
    /// Physical Z key.
    KeyZ,
    /// Physical digit 0 key.
    Digit0,
    /// Physical digit 1 key.
    Digit1,
    /// Physical digit 2 key.
    Digit2,
    /// Physical digit 3 key.
    Digit3,
    /// Physical digit 4 key.
    Digit4,
    /// Physical digit 5 key.
    Digit5,
    /// Physical digit 6 key.
    Digit6,
    /// Physical digit 7 key.
    Digit7,
    /// Physical digit 8 key.
    Digit8,
    /// Physical digit 9 key.
    Digit9,
    /// Function key F1.
    F1,
    /// Function key F2.
    F2,
    /// Function key F3.
    F3,
    /// Function key F4.
    F4,
    /// Function key F5.
    F5,
    /// Function key F6.
    F6,
    /// Function key F7.
    F7,
    /// Function key F8.
    F8,
    /// Function key F9.
    F9,
    /// Function key F10.
    F10,
    /// Function key F11.
    F11,
    /// Function key F12.
    F12,
    /// Escape physical key.
    Escape,
    /// Enter physical key.
    Enter,
    /// Tab physical key.
    Tab,
    /// Space physical key.
    Space,
    /// Backspace physical key.
    Backspace,
    /// Delete physical key.
    Delete,
    /// Insert physical key.
    Insert,
    /// Home physical key.
    Home,
    /// End physical key.
    End,
    /// PageUp physical key.
    PageUp,
    /// PageDown physical key.
    PageDown,
    /// ArrowLeft physical key.
    ArrowLeft,
    /// ArrowRight physical key.
    ArrowRight,
    /// ArrowUp physical key.
    ArrowUp,
    /// ArrowDown physical key.
    ArrowDown,
    /// ShiftLeft physical key.
    ShiftLeft,
    /// ShiftRight physical key.
    ShiftRight,
    /// ControlLeft physical key.
    ControlLeft,
    /// ControlRight physical key.
    ControlRight,
    /// AltLeft physical key.
    AltLeft,
    /// AltRight physical key.
    AltRight,
    /// SuperLeft physical key.
    SuperLeft,
    /// SuperRight physical key.
    SuperRight,
    /// CapsLock physical key.
    CapsLock,
    /// Minus physical key.
    Minus,
    /// Equal physical key.
    Equal,
    /// BracketLeft physical key.
    BracketLeft,
    /// BracketRight physical key.
    BracketRight,
    /// Backslash physical key.
    Backslash,
    /// The additional key between the left Shift and Z on ISO keyboards
    /// (`IntlBackslash`), absent from ANSI layouts.
    IntlBackslash,
    /// Semicolon physical key.
    Semicolon,
    /// Quote physical key.
    Quote,
    /// Backquote physical key.
    Backquote,
    /// Comma physical key.
    Comma,
    /// Period physical key.
    Period,
    /// Slash physical key.
    Slash,
    /// The ContextMenu (Menu/Application) key of PC keyboards. Built-in
    /// controls treat it like Shift+F10; see [`KeyEvent::requests_context_menu`].
    ContextMenu,
    /// A native key not yet named here. The code is meaningful only to its adapter.
    Native(u32),
}

impl KeyCode {
    /// The left key of the platform's primary modifier: [`Self::SuperLeft`]
    /// (Command) on macOS and [`Self::ControlLeft`] elsewhere, the key that
    /// [`Modifiers::primary`] tests. For pressing the primary modifier from
    /// automation and tests; a shortcut is bound with
    /// [`KeyChord::primary`](crate::KeyChord::primary).
    #[must_use]
    pub const fn primary() -> Self {
        if cfg!(target_os = "macos") {
            Self::SuperLeft
        } else {
            Self::ControlLeft
        }
    }

    /// Whether the key is held for what other keys then do.
    pub(crate) const fn is_modifier(self) -> bool {
        matches!(
            self,
            Self::ShiftLeft
                | Self::ShiftRight
                | Self::ControlLeft
                | Self::ControlRight
                | Self::AltLeft
                | Self::AltRight
                | Self::SuperLeft
                | Self::SuperRight
        )
    }
}

/// Physical transition reported by a platform adapter.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeyAction {
    /// Down notification; an already-held key becomes a repeat.
    Press,
    /// Explicit OS repeat; never a fresh press. A repeat for a key that is not
    /// held, such as one pressed before focus was regained, is an orphan: it
    /// never establishes a press, and the runtime refuses it without delivery.
    Repeat,
    /// Up notification; an unknown up is harmless.
    Release,
}

/// Classified transition after consulting the complete pressed-key set.
///
/// With the `serde` feature it implements `Serialize` and `Deserialize`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Deserialize, serde::Serialize))]
pub enum KeyTransition {
    /// Newly pressed; applications can start one action here.
    Pressed,
    /// Already held; automatic OS repeat does not add another held key.
    Repeated,
    /// A held key was released.
    Released,
    /// An up arrived for a key that was not held, for example after focus loss.
    UnmatchedRelease,
}

impl KeyTransition {
    /// Whether the key is down after this event: newly pressed or repeated.
    /// What a control does for as long as a key is held, such as stepping or
    /// moving a selection, answers both; what happens once per press tests for
    /// [`Self::Pressed`].
    ///
    /// ```
    /// use pert_ui_runtime::KeyTransition;
    ///
    /// assert!(KeyTransition::Pressed.is_down());
    /// assert!(KeyTransition::Repeated.is_down());
    /// assert!(!KeyTransition::Released.is_down());
    /// assert!(!KeyTransition::UnmatchedRelease.is_down());
    /// ```
    #[must_use]
    pub const fn is_down(self) -> bool {
        matches!(self, Self::Pressed | Self::Repeated)
    }
}

/// The direction of keyboard focus traversal through Tab stops.
///
/// [`Runtime::focus_next`](crate::Runtime::focus_next) moves in it,
/// [`Component::tab_navigation`](crate::Component::tab_navigation) is offered
/// it, and [`EditorTrigger::Tab`](crate::EditorTrigger::Tab) reports it. Tab
/// moves [`Forward`](Self::Forward) and Shift+Tab
/// [`Backward`](Self::Backward).
///
/// With the `serde` feature it implements `Serialize` and `Deserialize`.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Deserialize, serde::Serialize))]
pub enum FocusDirection {
    /// To the next stop in navigation order, as Tab moves.
    Forward,
    /// To the previous stop in navigation order, as Shift+Tab moves.
    Backward,
}
impl FocusDirection {
    /// Shift+Tab moves backward; Tab forward.
    pub(crate) fn from_shift(shift: bool) -> Self {
        if shift { Self::Backward } else { Self::Forward }
    }
}

/// Physical key event delivered to the focused component after state is updated.
///
/// This is not a text insertion. OS repetition is identified through the pressed
/// set; a component decides whether repeats are meaningful for its own action.
///
/// With the `serde` feature it implements `Serialize` and `Deserialize`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Deserialize, serde::Serialize),
    serde(deny_unknown_fields)
)]
pub struct KeyEvent {
    /// Layout-independent physical key position.
    pub code: KeyCode,
    /// Transition relative to the previously pressed-key set.
    pub transition: KeyTransition,
}

impl KeyEvent {
    /// Whether this is the first transition of a press of `code`.
    pub(crate) fn presses(self, code: KeyCode) -> bool {
        self.code == code && self.transition == KeyTransition::Pressed
    }
    /// Whether this key is the keyboard request for a context menu: the
    /// [`KeyCode::ContextMenu`] key, or F10 while Shift is held.
    ///
    /// This is the rule the built-in context-menu owners use (`ContextMenu`,
    /// the text editors and the `Select` anchors), so a custom component that
    /// tests it opens its menu on the same keys. Only the key and Shift are
    /// consulted; the caller decides which [`KeyTransition`]s act, normally a
    /// fresh [`KeyTransition::Pressed`].
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{KeyCode, KeyEvent, KeyTransition, Modifiers};
    ///
    /// let key = |code| KeyEvent { code, transition: KeyTransition::Pressed };
    /// let shift = Modifiers { shift: true, ..Modifiers::default() };
    /// assert!(key(KeyCode::ContextMenu).requests_context_menu(Modifiers::default()));
    /// assert!(key(KeyCode::F10).requests_context_menu(shift));
    /// assert!(!key(KeyCode::F10).requests_context_menu(Modifiers::default()));
    /// ```
    #[must_use]
    pub const fn requests_context_menu(self, modifiers: Modifiers) -> bool {
        match self.code {
            KeyCode::ContextMenu => true,
            KeyCode::F10 => modifiers.shift,
            _ => false,
        }
    }
}

/// Combined left/right modifier state. See [`KeyboardState::modifiers`] for
/// its source.
///
/// There are no per-key constants such as `Modifiers::CONTROL`: set the
/// fields and leave the rest at their defaults. [`Self::PRIMARY`] is the one
/// constant, the platform's primary modifier, which is Control on Windows and
/// Linux and Command on macOS.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::Modifiers;
///
/// let control = Modifiers { control: true, ..Modifiers::default() };
/// let control_shift = Modifiers { shift: true, ..control };
/// assert!(control.control && !control.shift);
/// assert!(control_shift.control && control_shift.shift);
/// assert_eq!(control == Modifiers::PRIMARY, !cfg!(target_os = "macos"));
/// ```
///
/// With the `serde` feature it implements `Serialize` and `Deserialize`.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Deserialize, serde::Serialize),
    serde(deny_unknown_fields)
)]
pub struct Modifiers {
    /// Either Shift key is held.
    pub shift: bool,
    /// Either Control key is held.
    #[doc(alias("CONTROL", "CTRL"))]
    pub control: bool,
    /// Either Alt key is held.
    #[doc(alias("ALT", "OPTION"))]
    pub alt: bool,
    /// Either platform Super/Command/Windows key is held.
    #[doc(alias("SUPER", "META", "WINDOWS"))]
    pub super_key: bool,
}

impl Modifiers {
    /// Exactly the platform's primary modifier: Command ([`Self::super_key`])
    /// on macOS and [`Self::control`] elsewhere, with no other modifier.
    ///
    /// [`KeyChord::primary`](crate::KeyChord::primary) binds these modifiers,
    /// [`Self::primary`] tests for them and [`KeyCode::primary`] names the left
    /// key that produces them, so one rule decides the primary modifier.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::Modifiers;
    ///
    /// assert!(Modifiers::PRIMARY.primary());
    /// assert!(!Modifiers::PRIMARY.shift && !Modifiers::PRIMARY.alt);
    /// ```
    pub const PRIMARY: Self = Self {
        shift: false,
        control: !cfg!(target_os = "macos"),
        alt: false,
        super_key: cfg!(target_os = "macos"),
    };

    /// Whether the platform's primary modifier is held: Command
    /// ([`Self::super_key`]) on macOS and [`Self::control`] elsewhere.
    ///
    /// This is the modifier [`KeyChord::primary`](crate::KeyChord::primary)
    /// binds and that built-in controls such as `ZoomView`
    /// test for their modified gestures. It says nothing about the other
    /// modifiers; check them separately when a gesture needs an exact
    /// combination.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::Modifiers;
    ///
    /// let control = Modifiers { control: true, ..Modifiers::default() };
    /// assert_eq!(control.primary(), !cfg!(target_os = "macos"));
    /// assert!(!Modifiers::default().primary());
    /// ```
    #[must_use]
    pub const fn primary(self) -> bool {
        if cfg!(target_os = "macos") {
            self.super_key
        } else {
            self.control
        }
    }
}

/// Physical pressed-key state and captured native control meanings for a runtime.
///
/// Supports simultaneous keys with no framework-imposed rollover limit. Actual
/// delivered combinations depend on keyboard hardware and the operating system.
/// This is UI presentation/input state, not a cross-thread keyboard transport.
/// Focus loss clears it; the focused component receives a reset notification.
/// Equality includes the latest event's captured meaning as well as held keys
/// and modifiers; it does not compare only the physical pressed set.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct KeyboardState {
    native_modifiers: Option<Modifiers>,
    held: BTreeMap<KeyCode, Held>,
    last_control_key: Option<(KeyEvent, KeyCode)>,
}

/// What was so when a held key was pressed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Held {
    /// The named control action it had.
    control: KeyCode,
    modifiers: Modifiers,
}

impl KeyboardState {
    /// Returns the named control action associated with a physical key event.
    ///
    /// Native adapters retain distinct opaque identities for numpad keys. Their
    /// named meaning (such as Enter or ArrowLeft with NumLock off) is captured
    /// at the initial press and remains fixed through repeats and the matching
    /// release, even if the native layout changes during the hold. Unnamed keys
    /// and headless presses without a captured native meaning retain their physical code.
    ///
    /// Use this for deciding a control's action, but use [`KeyEvent::code`] for
    /// arming and matching a release and [`Self::is_pressed`] for held ownership.
    /// Interpret the event during its callback: this is current input state,
    /// retaining the latest event's meaning and held mappings, not event history.
    /// Copied historical events cannot recover earlier meanings after another
    /// press/release cycle. Unmapped events fall back to their physical code.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{CommandKey, CommandKeyInput, KeyAction, KeyCode, Runtime};
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// // A synthetic opaque key for this example; real adapters own native codes.
    /// let physical = KeyCode::Native(42);
    /// let dispatch = ui.command_key_input(CommandKeyInput {
    ///     physical,
    ///     action: KeyAction::Press,
    ///     base: Some(CommandKey::Named(KeyCode::ArrowLeft)),
    ///     logical: Some(CommandKey::Named(KeyCode::ArrowLeft)),
    ///     has_text: false,
    ///     composing: false,
    /// })?;
    /// assert_eq!(dispatch.event.code, physical);
    /// assert!(ui.keyboard().is_pressed(physical));
    /// assert!(!ui.keyboard().is_pressed(KeyCode::ArrowLeft));
    /// assert_eq!(ui.keyboard().control_key(dispatch.event), KeyCode::ArrowLeft);
    /// # Ok::<(), pert_ui::RuntimeError>(())
    /// ```
    #[must_use]
    pub fn control_key(&self, event: KeyEvent) -> KeyCode {
        self.last_control_key
            .filter(|(last, _)| *last == event)
            .map(|(_, key)| key)
            .or_else(|| Some(self.held.get(&event.code)?.control))
            .unwrap_or(event.code)
    }

    /// Returns whether this physical key is currently held.
    #[must_use]
    pub fn is_pressed(&self, key: KeyCode) -> bool {
        self.held.contains_key(&key)
    }

    /// Iterates all held keys in deterministic key-code order, not press order.
    pub fn pressed(&self) -> impl Iterator<Item = KeyCode> + '_ {
        self.held.keys().copied()
    }

    /// Returns left/right-combined modifiers.
    ///
    /// Once the host has reported the operating system's modifier snapshot
    /// through `Runtime::native_modifiers`, that snapshot is returned: it also
    /// covers modifiers held before the window gained focus, which the pressed
    /// set never sees. Physical key events do not change it until the host
    /// reports the next snapshot. Before any report, and again after focus loss
    /// clears the state, the value is derived from the held modifier keys of
    /// [`Self::pressed`].
    #[must_use]
    pub fn modifiers(&self) -> Modifiers {
        if let Some(modifiers) = self.native_modifiers {
            return modifiers;
        }
        let held = |left, right| self.is_pressed(left) || self.is_pressed(right);
        Modifiers {
            shift: held(KeyCode::ShiftLeft, KeyCode::ShiftRight),
            control: held(KeyCode::ControlLeft, KeyCode::ControlRight),
            alt: held(KeyCode::AltLeft, KeyCode::AltRight),
            super_key: held(KeyCode::SuperLeft, KeyCode::SuperRight),
        }
    }

    /// The modifiers that decide whether `event` is a chord a component
    /// admits: for a repeat of a held key, those held when it was pressed, so a
    /// press a component admitted keeps repeating when modifiers change and a
    /// press it left to command bindings stays theirs; otherwise the current
    /// [`Self::modifiers`].
    ///
    /// Use it for admission only. A held step that changes with Shift, for
    /// example, still reads the current [`Self::modifiers`].
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{KeyAction, KeyCode, Modifiers, Runtime};
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.key_input(KeyCode::ArrowDown, KeyAction::Press)?;
    /// ui.native_modifiers(Modifiers::PRIMARY)?;
    /// let repeat = ui.key_input(KeyCode::ArrowDown, KeyAction::Repeat)?;
    /// assert_eq!(ui.keyboard().chord_modifiers(repeat), Modifiers::default());
    /// assert_eq!(ui.keyboard().modifiers(), Modifiers::PRIMARY);
    /// # Ok::<(), pert_ui::RuntimeError>(())
    /// ```
    #[must_use]
    pub fn chord_modifiers(&self, event: KeyEvent) -> Modifiers {
        let pressed_with = match event.transition {
            KeyTransition::Repeated => self.held.get(&event.code).map(|held| held.modifiers),
            _ => None,
        };
        pressed_with.unwrap_or_else(|| self.modifiers())
    }

    pub(crate) fn apply(&mut self, code: KeyCode, action: KeyAction) -> KeyEvent {
        self.apply_control_key(code, action, code)
    }

    pub(crate) fn apply_control_key(
        &mut self,
        code: KeyCode,
        action: KeyAction,
        named: KeyCode,
    ) -> KeyEvent {
        let held = self.held.get(&code).map(|held| held.control);
        let (transition, control) = match (action, held) {
            // An orphan repeat is reported but never establishes a press.
            (KeyAction::Repeat, held) => (KeyTransition::Repeated, held.unwrap_or(code)),
            (KeyAction::Press, Some(control)) => (KeyTransition::Repeated, control),
            (KeyAction::Press, None) => (KeyTransition::Pressed, named),
            (KeyAction::Release, Some(control)) => (KeyTransition::Released, control),
            (KeyAction::Release, None) => (KeyTransition::UnmatchedRelease, code),
        };
        match transition {
            KeyTransition::Pressed => {
                let modifiers = Modifiers::default();
                self.held.insert(code, Held { control, modifiers });
                // A modifier counts itself among those held.
                let modifiers = self.modifiers();
                self.held.insert(code, Held { control, modifiers });
            }
            KeyTransition::Released => {
                self.held.remove(&code);
            }
            KeyTransition::Repeated | KeyTransition::UnmatchedRelease => {}
        }
        let event = KeyEvent { code, transition };
        self.last_control_key = Some((event, control));
        event
    }

    pub(crate) fn set_modifiers(&mut self, modifiers: Modifiers) {
        self.native_modifiers = Some(modifiers);
    }
    pub(crate) fn clear(&mut self) {
        self.native_modifiers = None;
        self.held.clear();
        self.last_control_key = None;
    }
}
