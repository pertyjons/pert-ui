use super::*;

const NONE: Modifiers = Modifiers {
    shift: false,
    control: false,
    alt: false,
    super_key: false,
};

fn key(code: KeyCode, key: CommandKey, modifiers: Modifiers) -> Option<Key> {
    Some(Key {
        code,
        key,
        modifiers,
    })
}

#[test]
fn keys_and_chords_are_read_by_name() {
    let (control, shift) = (true, true);
    let named = |code| key(code, CommandKey::Named(code), NONE);
    assert_eq!(Key::read("Enter"), named(KeyCode::Enter));
    assert_eq!(Key::read("F12"), named(KeyCode::F12));
    assert_eq!(Key::read("Esc"), named(KeyCode::Escape));
    assert_eq!(
        Key::read("Ctrl+Shift+S"),
        key(
            KeyCode::KeyS,
            CommandKey::Character('s'),
            Modifiers {
                control,
                shift,
                ..NONE
            }
        )
    );
    let plus = |modifiers| key(KeyCode::Equal, CommandKey::Character('+'), modifiers);
    assert_eq!(Key::read("+"), plus(NONE));
    assert_eq!(Key::read("ctrl++"), plus(Modifiers { control, ..NONE }));
    let primary = Key::read("Primary+A").map(|key| key.modifiers);
    assert_eq!(primary, Some(Modifiers::PRIMARY));
}

#[test]
fn names_that_are_no_keys_are_refused() {
    for name in [
        "",
        "Ctrl",
        "Ctrl+",
        "Hyper+A",
        "Ctrl+Ctrl+A",
        "enter",
        "KeyA",
        "Hello",
        "é",
        "+A",
    ] {
        assert_eq!(Key::read(name), None, "{name}");
    }
    assert_eq!(modifiers("Ctrl+A"), None);
}
