use super::*;
use crate::host::HostIntegration;
use crate::*;
use std::time::Duration;
fn setup() -> (Runtime, NativeIme, Signal<String>) {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(320.0, 100.0, 1.0).unwrap())
        .unwrap();
    let value = ui.signal("original".to_owned());
    let id = ui
        .mount_tree(Element::new("field", TextField::new(value.clone())))
        .unwrap();
    ui.focus(&id).unwrap();
    ui.flush(Duration::ZERO).unwrap();
    ui.paint().unwrap();
    let mut ime = NativeIme::default();
    assert!(ime.reconcile(&ui));
    ime.receive(&mut ui, Ime::Enabled).unwrap();
    (ui, ime, value)
}
#[test]
fn discarded_composition_cannot_commit_before_or_after_reconciliation() {
    for cancel in [0, 1, 2] {
        let (mut ui, mut ime, value) = setup();
        ime.receive(&mut ui, Ime::Preedit("pending".into(), Some((7, 7))))
            .unwrap();
        match cancel {
            0 => {
                value.set("external".into()).unwrap();
            }
            1 => {
                ui.key_input(KeyCode::Escape, KeyAction::Press).unwrap();
            }
            _ => {
                ui.pointer_input(PointerEvent::new(
                    Point::new(30.0, 15.0).unwrap(),
                    PointerKind::Press(PointerButton::Primary),
                ))
                .unwrap();
            }
        }
        let expected = value.get().unwrap();
        ime.receive(&mut ui, Ime::Commit("stale".into())).unwrap();
        assert_eq!(value.get().unwrap(), expected);
        assert!(
            !ime.is_composing(),
            "a refused commit ends the composition too"
        );
        assert!(ime.reconcile(&ui));
        ime.receive(&mut ui, Ime::Commit("also stale".into()))
            .unwrap();
        assert_eq!(value.get().unwrap(), expected);
        ime.receive(&mut ui, Ime::Enabled).unwrap();
        ime.receive(&mut ui, Ime::Commit("fresh".into())).unwrap();
        assert!(value.get().unwrap().contains("fresh"));
    }
}
#[test]
fn enabled_composition_commits_and_enter_during_preedit_only_confirms_ime() {
    let (mut ui, mut ime, value) = setup();
    ime.receive(&mut ui, Ime::Preedit("å".into(), Some((2, 2))))
        .unwrap();
    ui.key_input(KeyCode::Enter, KeyAction::Press).unwrap();
    assert_eq!(value.get().unwrap(), "original");
    ime.receive(&mut ui, Ime::Preedit("".into(), None)).unwrap();
    ime.receive(&mut ui, Ime::Commit("å".into())).unwrap();
    assert_eq!(value.get().unwrap(), "åoriginal");
}
/// OS-supplied payloads the field would reject never reach it as a
/// component failure: controls are filtered from commits, an oversized
/// commit is dropped, and a malformed preedit is not shown.
#[test]
fn invalid_ime_payloads_are_filtered_at_the_adapter() {
    let (mut ui, mut ime, value) = setup();
    for malformed in [
        Ime::Preedit("a\u{0}b".into(), None),
        Ime::Preedit("a\u{2028}b".into(), None),
        Ime::Preedit("a\u{2029}b".into(), None),
        Ime::Preedit("x".repeat(TextEditError::MAX_TEXT_BYTES + 1), None),
        Ime::Preedit("å".into(), Some((1, 1))),
    ] {
        ime.receive(&mut ui, Ime::Preedit("pending".into(), None))
            .unwrap();
        let composing = |ui: &Runtime| {
            ui.inspect().components.into_iter().any(|component| {
                component.details.properties.get("composing") == Some(&InspectValue::Bool(true))
            })
        };
        assert!(composing(&ui));
        ime.receive(&mut ui, malformed).unwrap();
        assert!(
            !composing(&ui),
            "malformed preedit clears the shown composition"
        );
        assert!(ime.is_composing(), "the IME still composes");
        assert_eq!(value.get().unwrap(), "original");
    }
    for text in ["a\u{0}b", "a\u{2028}b", "a\u{2029}b"] {
        assert_eq!(
            crate::host::sanitize_preedit(text, None),
            TextPreedit::empty()
        );
    }
    assert_eq!(
        crate::host::sanitize_preedit("åä", Some(2..4)),
        TextPreedit::new("åä", Some(2..4)).unwrap()
    );
    ime.receive(&mut ui, Ime::Commit("a\u{85}b\u{0}".into()))
        .unwrap();
    assert!(!ime.is_composing());
    assert_eq!(value.get().unwrap(), "aboriginal");
    ime.receive(
        &mut ui,
        Ime::Commit("x".repeat(TextEditError::MAX_TEXT_BYTES + 1)),
    )
    .unwrap();
    ime.receive(&mut ui, Ime::Commit("\u{85}".into())).unwrap();
    assert_eq!(value.get().unwrap(), "aboriginal");
}
/// Work queued by the work of the leading flush can still move focus before
/// the text is delivered; the composition then ends with its own field.
#[test]
fn composed_text_never_reaches_a_field_focused_while_it_is_delivered() {
    for event in [
        Ime::Commit("stale".into()),
        Ime::Preedit("stale".into(), None),
    ] {
        let mut ui = crate::noto_runtime();
        ui.set_viewport(Viewport::new(320.0, 100.0, 1.0).unwrap())
            .unwrap();
        let texts = [ui.signal(String::new()), ui.signal(String::new())];
        let field = |key: &'static str, text: &Signal<String>| {
            Element::new(key, TextField::new(text.clone()))
        };
        let root = ui
            .mount_tree(Element::new(
                "root",
                Column::new([field("first", &texts[0]), field("second", &texts[1])]),
            ))
            .unwrap();
        ui.flush(Duration::ZERO).unwrap();
        let first = ui.find(&root, &["first"]).unwrap().unwrap();
        let second = ui.find(&root, &["second"]).unwrap().unwrap();
        ui.focus(&first).unwrap();
        ui.flush(Duration::ZERO).unwrap();
        let mut ime = NativeIme::default();
        assert!(ime.reconcile(&ui));
        ime.receive(&mut ui, Ime::Enabled).unwrap();
        let target = second.clone();
        let _task = ui
            .defer(move |ui| ui.defer(move |ui| ui.focus(&target)).map(|_| ()))
            .unwrap();
        ime.receive(&mut ui, event).unwrap();
        assert_eq!(ui.focused(), Some(second));
        assert!(
            !ime.is_composing(),
            "a refused composition holds no key text"
        );
        assert_eq!(texts.each_ref().map(|text| text.get().unwrap()), ["", ""]);
        assert!(!ui.inspect().components.iter().any(|component| {
            component.details.properties.get("composing") == Some(&InspectValue::Bool(true))
        }));
    }
}
/// Ending a composition clears its preedit even while the caret is clipped,
/// where the field reports no candidate anchor.
#[test]
fn a_clipped_caret_does_not_keep_the_composition() {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(320.0, 200.0, 1.0).unwrap())
        .unwrap();
    let text = ui.signal(String::new());
    let root = ui
        .mount_tree(Element::new(
            "root",
            Column::new([
                Element::new("above", Label::new("Above")),
                Element::new("field", TextField::new(text)),
            ]),
        ))
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    let field = ui.find(&root, &["field"]).unwrap().unwrap();
    ui.focus(&field).unwrap();
    ui.flush(Duration::ZERO).unwrap();
    let mut ime = NativeIme::default();
    assert!(ime.reconcile(&ui));
    ime.receive(&mut ui, Ime::Enabled).unwrap();
    ime.receive(&mut ui, Ime::Preedit("pending".into(), None))
        .unwrap();
    let composing = |ui: &Runtime| {
        ui.inspect().components.iter().any(|component| {
            component.details.properties.get("composing") == Some(&InspectValue::Bool(true))
        })
    };
    assert!(composing(&ui));
    ui.set_viewport(Viewport::new(320.0, 4.0, 1.0).unwrap())
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    assert!(ui.text_input_state().is_none());
    ime.receive(&mut ui, Ime::Disabled).unwrap();
    assert!(!composing(&ui));
    assert!(
        !ime.is_composing() && !ime.is_enabled(),
        "key text is admitted again"
    );
}
