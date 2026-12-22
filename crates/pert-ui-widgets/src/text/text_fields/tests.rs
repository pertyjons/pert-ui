use super::{editor::Editor, menu::FieldMenu};

/// `Editor::new` falls back to no menu if construction ever failed, which would
/// silently remove the clipboard menu from every bound field. The keys are
/// distinct constants today; this keeps that true.
#[test]
fn field_menu_is_always_constructible() {
    let ui = crate::noto_runtime();
    let value = ui.signal(String::new());
    assert!(FieldMenu::new(&value).is_ok());
    let mut keys: Vec<_> = FieldMenu::ACTIONS.iter().map(|(_, key, _)| *key).collect();
    keys.sort_unstable();
    let unique = keys.len();
    keys.dedup();
    assert_eq!(keys.len(), unique, "menu action keys must stay distinct");
    assert!(
        keys.iter().all(|key| !key.trim().is_empty()),
        "menu action keys must stay nonempty"
    );
    assert!(Editor::<()>::new(Some(value), false).menu.is_some());
}
