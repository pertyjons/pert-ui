//! Document contracts through the optional dependency and the public facade.
use pert_ui::testing::HostIntegration;
use pert_ui::*;
use pert_ui_extras::document::*;
use std::{cell::RefCell, rc::Rc, time::Duration};

type Result = std::result::Result<(), Box<dyn std::error::Error>>;
fn frame(ui: &mut Runtime) {
    ui.flush(Duration::ZERO).unwrap();
    ui.paint().unwrap();
}
fn key(ui: &mut Runtime, k: KeyCode) {
    ui.key_input(k, KeyAction::Press).unwrap();
    ui.key_input(k, KeyAction::Release).unwrap();
}
fn chord(ui: &mut Runtime, k: KeyCode) {
    ui.key_input(KeyCode::primary(), KeyAction::Press).unwrap();
    key(ui, k);
    ui.key_input(KeyCode::primary(), KeyAction::Release)
        .unwrap();
}

#[test]
fn edit_undo_and_external_conflict() -> Result {
    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(300., 140., 1.)?)?;
    ui.set_clipboard(Memory("stale".into()))?;
    let original = TextDocument::new("one\ntwo")?;
    let signal = ui.signal(original.clone());
    let events = Rc::new(RefCell::new(Vec::new()));
    let changes = events.clone();
    let id = ui.mount_tree(Element::new(
        "editor",
        Document::edit(signal.clone()).on_change(move |c, d| {
            assert_eq!(c.result, d.revision());
            changes.borrow_mut().push(c.kind);
            Ok(())
        }),
    ))?;
    frame(&mut ui);
    ui.focus(&id)?;
    frame(&mut ui);
    key(&mut ui, KeyCode::End);
    key(&mut ui, KeyCode::Delete);
    assert_eq!(signal.get()?.to_string(), "onetwo");
    let merged = signal.get()?.revision();
    chord(&mut ui, KeyCode::KeyZ);
    assert_eq!(signal.get()?.revision(), original.revision());
    ui.key_input(KeyCode::ShiftLeft, KeyAction::Press)?;
    chord(&mut ui, KeyCode::KeyZ);
    ui.key_input(KeyCode::ShiftLeft, KeyAction::Release)?;
    assert_eq!(signal.get()?.revision(), merged);
    assert_eq!(
        *events.borrow(),
        [ChangeKind::Edit, ChangeKind::Undo, ChangeKind::Redo]
    );
    signal.set(TextDocument::new("external")?)?;
    assert_eq!(
        ui.text_command(&id, TextCommand::Paste)?,
        TextCommandOutcome::Unavailable
    );
    frame(&mut ui);
    assert_eq!(signal.get()?.to_string(), "external");
    Ok(())
}

#[test]
fn preedit_crosses_paragraphs_and_revocation_cancels() -> Result {
    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(300., 140., 1.)?)?;
    let doc = ui.signal(TextDocument::new("a\nb")?);
    let allowed = ui.signal(true);
    let id = ui.mount_tree(Element::new(
        "editor",
        Document::edit(doc.clone()).editable(allowed.read_only()),
    ))?;
    frame(&mut ui);
    ui.focus(&id)?;
    frame(&mut ui);
    ui.text_command(&id, TextCommand::SelectAll)?;
    ui.text_preedit(&TextPreedit::new("漢", Some(3..3))?)?;
    frame(&mut ui);
    assert_eq!(doc.get()?.to_string(), "a\nb");
    assert!(ui.text_input_state().is_some());
    allowed.set(false)?;
    frame(&mut ui);
    assert!(ui.text_input_state().is_none());
    ui.text_input("refused")?;
    assert_eq!(doc.get()?.to_string(), "a\nb");
    allowed.set(true)?;
    frame(&mut ui);
    ui.text_input("漢")?;
    frame(&mut ui);
    assert_eq!(doc.get()?.to_string(), "漢");
    Ok(())
}

#[derive(Default)]
struct Memory(String);
impl Clipboard for Memory {
    fn read_text(&mut self) -> std::result::Result<String, ClipboardError> {
        Ok(self.0.clone())
    }
    fn write_text(&mut self, s: &str) -> std::result::Result<(), ClipboardError> {
        self.0 = s.to_owned();
        Ok(())
    }
}
#[test]
fn viewer_copies_large_text_without_exposing_it_in_inspection() -> Result {
    let mut ui = Runtime::new();
    ui.set_clipboard(Memory::default())?;
    ui.set_viewport(Viewport::new(300., 140., 2.)?)?;
    let text = "private אבג\na\u{301}\t🦀\n".repeat(5000);
    let signal = ui.signal(TextDocument::new(&text)?);
    let id = ui.mount_tree(Element::new("viewer", Document::view(signal.read_only())))?;
    frame(&mut ui);
    ui.focus(&id)?;
    frame(&mut ui);
    assert_eq!(
        ui.text_command(&id, TextCommand::SelectAll)?,
        TextCommandOutcome::Handled
    );
    assert_eq!(
        ui.text_command(&id, TextCommand::Copy)?,
        TextCommandOutcome::Handled
    );
    assert_eq!(ui.clipboard_text()?, text);
    assert_eq!(
        ui.text_command(&id, TextCommand::Cut)?,
        TextCommandOutcome::Unavailable
    );
    assert!(ui.text_input_state().is_none());
    assert!(!format!("{:?}", ui.inspect()).contains("private"));
    frame(&mut ui);
    Ok(())
}

#[test]
fn horizontal_navigation_crosses_empty_paragraphs_and_graphemes() -> Result {
    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(300., 140., 1.)?)?;
    let doc = ui.signal(TextDocument::new("a\n\ne\u{301}b")?);
    let id = ui.mount_tree(Element::new("editor", Document::edit(doc.clone())))?;
    frame(&mut ui);
    ui.focus(&id)?;
    frame(&mut ui);
    for _ in 0..4 {
        key(&mut ui, KeyCode::ArrowRight);
    }
    ui.text_input("!")?;
    assert_eq!(doc.get()?.to_string(), "a\n\ne\u{301}!b");
    for _ in 0..4 {
        key(&mut ui, KeyCode::ArrowLeft);
    }
    ui.text_input("?")?;
    assert_eq!(doc.get()?.to_string(), "a?\n\ne\u{301}!b");
    Ok(())
}

#[test]
fn page_extends_selection_and_stale_cut_preserves_clipboard() -> Result {
    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(300., 140., 1.)?)?;
    ui.set_clipboard(Memory("initial".into()))?;
    let text = "word\n".repeat(100);
    let doc = ui.signal(TextDocument::new(&text)?);
    let id = ui.mount_tree(Element::new("editor", Document::edit(doc.clone())))?;
    frame(&mut ui);
    ui.focus(&id)?;
    frame(&mut ui);
    ui.key_input(KeyCode::ShiftLeft, KeyAction::Press)?;
    key(&mut ui, KeyCode::PageDown);
    ui.key_input(KeyCode::ShiftLeft, KeyAction::Release)?;
    frame(&mut ui);
    assert_eq!(
        ui.text_command(&id, TextCommand::Copy)?,
        TextCommandOutcome::Handled
    );
    let page = ui.clipboard_text()?;
    assert!(text.starts_with(&page) && (10..100).contains(&page.len()));
    ui.text_command(&id, TextCommand::SelectAll)?;
    doc.set(TextDocument::new("fresh")?)?;
    assert_eq!(
        ui.text_command(&id, TextCommand::Cut)?,
        TextCommandOutcome::Unavailable
    );
    assert_eq!(ui.clipboard_text()?, page);
    Ok(())
}

#[test]
fn at_capacity_refuses_without_history_or_notification() -> Result {
    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(320., 160., 2.)?)?;
    let original = TextDocument::new(&"word ".repeat(3276))?;
    let doc = ui.signal(original.clone());
    let events = Rc::new(RefCell::new(Vec::new()));
    let changes = events.clone();
    let id = ui.mount_tree(Element::new(
        "editor",
        Document::edit(doc.clone()).on_change(move |change, _| {
            changes.borrow_mut().push(change.kind);
            Ok(())
        }),
    ))?;
    frame(&mut ui);
    ui.focus(&id)?;
    frame(&mut ui);
    ui.text_input("abcd")?;
    frame(&mut ui);
    let at_limit = doc.get()?;
    assert_eq!(at_limit.len(), TextDocument::MAX_PARAGRAPH_BYTES);
    ui.text_input("x")?;
    frame(&mut ui);
    assert_eq!(doc.get()?.revision(), at_limit.revision());
    chord(&mut ui, KeyCode::KeyZ);
    assert_eq!(doc.get()?.revision(), original.revision());
    assert_eq!(*events.borrow(), [ChangeKind::Edit, ChangeKind::Undo]);
    Ok(())
}

#[test]
fn wrapped_jump_and_reflow_keep_the_caret_in_view() -> Result {
    let mut ui = Runtime::new();
    let doc = ui.signal(TextDocument::new(&format!(
        "{}end",
        ("abcd ".repeat(60) + "\n").repeat(500)
    ))?);
    ui.set_viewport(Viewport::new(240., 140., 1.)?)?;
    let id = ui.mount_tree(Element::new("editor", Document::edit(doc.clone())))?;
    frame(&mut ui);
    ui.focus(&id)?;
    frame(&mut ui);
    chord(&mut ui, KeyCode::End);
    frame(&mut ui);
    for width in [240., 360., 180.] {
        ui.set_viewport(Viewport::new(width, 140., 1.)?)?;
        frame(&mut ui);
        let c = ui
            .inspect()
            .components
            .into_iter()
            .find(|c| c.key == "editor")
            .unwrap();
        let InspectValue::Text(visible) = &c.details.properties["visible_paragraphs"] else {
            panic!()
        };
        assert!(visible.ends_with("..501"), "{visible}");
    }
    ui.text_input("!")?;
    assert_eq!(doc.get()?.paragraph(500), Some("end!"));
    Ok(())
}

#[test]
fn same_key_mode_switch_revokes_ime_and_forgets_undo() -> Result {
    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(300., 140., 1.)?)?;
    let doc = ui.signal(TextDocument::new("start")?);
    let edit = || Element::new("document", Document::edit(doc.clone()));
    let root = ui.mount_tree(Element::new("row", Row::new([edit()])))?;
    frame(&mut ui);
    let id = ui.children(&root)?[0].clone();
    ui.focus(&id)?;
    frame(&mut ui);
    ui.text_input("x")?;
    ui.text_preedit(&TextPreedit::new("漢", Some(3..3))?)?;
    frame(&mut ui);
    ui.reconcile_children(
        &root,
        vec![Element::new(
            "document",
            Document::view(doc.read_only()).editable(true),
        )],
    )?;
    frame(&mut ui);
    assert_eq!(ui.children(&root)?[0], id);
    assert!(ui.text_input_state().is_none());
    ui.text_input("no")?;
    assert_eq!(doc.get()?.to_string(), "xstart");
    ui.reconcile_children(&root, vec![edit()])?;
    frame(&mut ui);
    assert!(ui.text_input_state().is_some());
    chord(&mut ui, KeyCode::KeyZ);
    assert_eq!(doc.get()?.to_string(), "xstart");
    Ok(())
}

#[test]
fn replacing_many_packed_lines_preserves_undo_within_budget() -> Result {
    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(300., 140., 1.)?)?;
    let original = TextDocument::new(&"log line\n".repeat(60_000))?;
    let doc = ui.signal(original.clone());
    let id = ui.mount_tree(Element::new("editor", Document::edit(doc.clone())))?;
    frame(&mut ui);
    ui.focus(&id)?;
    frame(&mut ui);
    ui.text_command(&id, TextCommand::SelectAll)?;
    ui.text_input("x")?;
    assert_eq!(doc.get()?.len(), 1);
    chord(&mut ui, KeyCode::KeyZ);
    assert_eq!(doc.get()?.revision(), original.revision());
    Ok(())
}
