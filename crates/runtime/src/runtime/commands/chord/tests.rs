use super::*;

/// Presents a chord in an explicit platform convention.
struct Label(KeyChord, bool);
impl std::fmt::Display for Label {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.write_label(f, self.1)
    }
}

#[test]
fn chords_are_presented_in_each_platform_convention() {
    let all = Modifiers {
        shift: true,
        control: true,
        alt: true,
        super_key: true,
    };
    let chord = KeyChord::new(CommandKey::Character('s'), all);
    assert_eq!(Label(chord, false).to_string(), "Ctrl+Alt+Shift+Super+S");
    assert_eq!(Label(chord, true).to_string(), "Ctrl+Option+Shift+Cmd+S");
    let named = |code| KeyChord::named(code);
    assert_eq!(
        Label(named(KeyCode::PageDown), false).to_string(),
        "Page Down"
    );
    assert_eq!(Label(named(KeyCode::ArrowLeft), false).to_string(), "Left");
    assert_eq!(
        Label(named(KeyCode::Native(0x2a)), false).to_string(),
        "Key 0x2a"
    );
    let space = KeyChord::new(CommandKey::Character(' '), Modifiers::default());
    assert_eq!(Label(space, false).to_string(), "Space");
    let punctuation = KeyChord::new(CommandKey::Character('+'), Modifiers::default());
    assert_eq!(Label(punctuation, false).to_string(), "+");
    // The physical fallback never appears in the presented chord.
    let fallback = KeyChord::primary('z').physical_fallback(KeyCode::KeyY);
    assert!(fallback.to_string().ends_with('Z'));
}
