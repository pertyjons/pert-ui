//! Document contracts through the optional dependency and the public facade.
use pert_ui::testing::Driver;
use pert_ui::testing::HostIntegration;
use pert_ui::*;
use pert_ui_extras::document::*;
use std::{cell::RefCell, rc::Rc, time::Duration};

type Result = std::result::Result<(), Box<dyn std::error::Error>>;
fn frame(ui: &mut Runtime) {
    ui.flush(ui.now()).unwrap();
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
    let mut ui = crate::noto_runtime();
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
    let mut ui = crate::noto_runtime();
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
    let mut ui = crate::noto_runtime();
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
    let mut ui = crate::noto_runtime();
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
    let mut ui = crate::noto_runtime();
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
    let mut ui = crate::noto_runtime();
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
    let mut ui = crate::noto_runtime();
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
    let mut ui = crate::noto_runtime();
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
    let mut ui = crate::noto_runtime();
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

fn prop(ui: &Runtime, name: &str) -> InspectValue {
    ui.inspect()
        .components
        .into_iter()
        .find(|c| c.key == "editor")
        .unwrap()
        .details
        .properties[name]
        .clone()
}

#[test]
fn refused_lf_cut_preserves_clipboard_and_normalizes_commits() -> Result {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(300., 140., 1.)?)?;
    ui.set_clipboard(Memory("keep".into()))?;
    let original = TextDocument::new(&format!("{}\n{}", "a".repeat(10_000), "b".repeat(10_000)))?;
    let doc = ui.signal(original.clone());
    let id = ui.mount_tree(Element::new(
        "editor",
        Document::edit(doc.clone()).wrap(false),
    ))?;
    frame(&mut ui);
    ui.focus(&id)?;
    frame(&mut ui);
    key(&mut ui, KeyCode::End);
    ui.key_input(KeyCode::ShiftLeft, KeyAction::Press)?;
    key(&mut ui, KeyCode::ArrowRight);
    ui.key_input(KeyCode::ShiftLeft, KeyAction::Release)?;
    assert_eq!(
        prop(&ui, "selection"),
        InspectValue::Text("10000..10001".into())
    );
    assert_eq!(
        ui.text_command(&id, TextCommand::Cut)?,
        TextCommandOutcome::Unavailable
    );
    assert_eq!(ui.clipboard_text()?, "keep");
    assert_eq!(doc.get()?.revision(), original.revision());
    ui.text_command(&id, TextCommand::SelectAll)?;
    ui.text_input("x\r\ny\rz\u{85}å\u{2028}b\u{2029}")?;
    assert_eq!(doc.get()?.to_string(), "x\ny\nz\nå\nb\n");
    Ok(())
}

#[test]
fn revoked_paste_cannot_collapse_a_matching_selection() -> Result {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(300., 140., 1.)?)?;
    ui.set_clipboard(Memory("word".into()))?;
    let allowed = ui.signal(true);
    let doc = ui.signal(TextDocument::new("word")?);
    let id = ui.mount_tree(Element::new(
        "editor",
        Document::edit(doc.clone()).editable(allowed.read_only()),
    ))?;
    frame(&mut ui);
    ui.focus(&id)?;
    frame(&mut ui);
    ui.text_command(&id, TextCommand::SelectAll)?;
    allowed.set(false)?;
    assert_eq!(
        ui.text_command(&id, TextCommand::Paste)?,
        TextCommandOutcome::Unavailable
    );
    frame(&mut ui);
    assert_eq!(prop(&ui, "selection"), InspectValue::Text("0..4".into()));
    Ok(())
}

#[test]
fn cancel_preedit_restores_wrapped_scroll_and_navigation_preserves_column() -> Result {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(300., 140., 1.)?)?;
    let doc = ui.signal(TextDocument::new(&format!(
        "abc\n\ndef\n{}",
        ("text ".repeat(120) + "\n").repeat(300)
    ))?);
    let id = ui.mount_tree(Element::new("editor", Document::edit(doc.clone())))?;
    frame(&mut ui);
    ui.focus(&id)?;
    frame(&mut ui);
    key(&mut ui, KeyCode::End);
    key(&mut ui, KeyCode::ArrowDown);
    key(&mut ui, KeyCode::ArrowDown);
    assert_eq!(prop(&ui, "selection"), InspectValue::Text("8..8".into()));
    for _ in 0..15 {
        key(&mut ui, KeyCode::PageDown);
    }
    frame(&mut ui);
    let before = prop(&ui, "scroll");
    ui.text_preedit(&TextPreedit::new("x", Some(1..1))?)?;
    frame(&mut ui);
    ui.text_preedit(&TextPreedit::new("", None)?)?;
    frame(&mut ui);
    assert_eq!(prop(&ui, "scroll"), before);
    Ok(())
}

#[test]
fn rtl_collapse_follows_visual_edges_and_modified_enter_is_not_an_edit() -> Result {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(300., 140., 1.)?)?;
    let doc = ui.signal(TextDocument::new("אבג")?);
    let id = ui.mount_tree(Element::new("editor", Document::edit(doc.clone())))?;
    frame(&mut ui);
    ui.focus(&id)?;
    frame(&mut ui);
    ui.text_command(&id, TextCommand::SelectAll)?;
    key(&mut ui, KeyCode::ArrowLeft);
    assert_eq!(prop(&ui, "selection"), InspectValue::Text("6..6".into()));
    chord(&mut ui, KeyCode::Enter);
    assert_eq!(doc.get()?.to_string(), "אבג");
    Ok(())
}

#[test]
fn layout_edits_validate_graphemes_and_retain_the_selection_on_error() -> Result {
    let source = TextDocument::new("e\u{301}\ntwo")?;
    let mut layout = DocumentLayout::new(source.clone());
    assert!(layout.select(1, 1).is_err());
    assert!(layout.select(2, 2).is_err());
    assert!(layout.select(0, source.len() + 1).is_err());
    layout.select(5, 3)?;
    assert!(layout.replace_selection("\r").is_err());
    assert_eq!(layout.selection().range(), 3..5);
    let (edited, change) = layout.replace_selection("T")?;
    assert_eq!(edited.to_string(), "e\u{301}Two");
    assert_eq!(change.unwrap().base, source.revision());
    assert_eq!(layout.selection().range(), 4..4);
    assert!(layout.scroll_by(f64::NAN).is_err());
    assert!(layout.scroll_horizontal_by(f32::INFINITY).is_err());
    Ok(())
}

#[test]
fn revoking_writes_dismisses_the_open_clipboard_menu() -> Result {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(400., 280., 1.)?)?;
    ui.set_clipboard(Memory("example".into()))?;
    let allowed = ui.signal(true);
    let doc = ui.signal(TextDocument::new("one")?);
    let id = ui.mount_tree(Element::new(
        "editor",
        Document::edit(doc).editable(allowed.read_only()),
    ))?;
    frame(&mut ui);
    ui.focus(&id)?;
    frame(&mut ui);
    key(&mut ui, KeyCode::ContextMenu);
    frame(&mut ui);
    let visible = |ui: &Runtime| {
        ui.inspect()
            .components
            .iter()
            .any(|c| c.key == "menu" && c.visible)
    };
    assert!(visible(&ui));
    allowed.set(false)?;
    frame(&mut ui);
    assert!(!visible(&ui));
    Ok(())
}

#[test]
fn composition_ends_on_focus_loss_hiding_replacement_and_unmount() -> Result {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(300., 140., 1.)?)?;
    let doc = ui.signal(TextDocument::new("one\ntwo")?);
    let id = ui.mount_tree(Element::new("editor", Document::edit(doc.clone())))?;
    frame(&mut ui);
    let compose = |ui: &mut Runtime| -> std::result::Result<_, Box<dyn std::error::Error>> {
        ui.focus(&id)?;
        frame(ui);
        ui.text_command(&id, TextCommand::SelectAll)?;
        ui.text_preedit(&TextPreedit::new("漢", Some(3..3))?)?;
        frame(ui);
        Ok(ui.text_input_state().unwrap().1.session)
    };
    let before_blur = compose(&mut ui)?;
    ui.clear_focus();
    frame(&mut ui);
    assert!(ui.text_input_state().is_none());
    let before_hide = compose(&mut ui)?;
    assert_ne!(before_blur, before_hide);
    ui.set_visible(&id, false)?;
    frame(&mut ui);
    assert!(ui.text_input_state().is_none());
    ui.set_visible(&id, true)?;
    frame(&mut ui);
    let before_replace = compose(&mut ui)?;
    assert_ne!(before_hide, before_replace);
    assert_eq!(doc.get()?.to_string(), "one\ntwo");
    doc.set(TextDocument::new("host")?)?;
    frame(&mut ui);
    assert_ne!(ui.text_input_state().unwrap().1.session, before_replace);
    assert_eq!(prop(&ui, "selection"), InspectValue::Text("0..0".into()));
    compose(&mut ui)?;
    ui.unmount(&id)?;
    frame(&mut ui);
    assert!(ui.text_input_state().is_none());
    assert!(ui.next_deadline().is_none());
    assert_eq!(doc.get()?.to_string(), "host");
    Ok(())
}

#[test]
fn replacing_a_scrolled_source_during_preedit_resets_even_for_the_same_revision() -> Result {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(300., 140., 1.)?)?;
    let snapshot = TextDocument::new(&"old row\n".repeat(300))?;
    let old = ui.signal(snapshot.clone());
    let new = ui.signal(snapshot.clone());
    let editor = |signal| Element::new("editor", Document::edit(signal));
    let root = ui.mount_tree(Element::new("row", Row::new([editor(old.clone())])))?;
    frame(&mut ui);
    let id = ui.children(&root)?[0].clone();
    ui.focus(&id)?;
    frame(&mut ui);
    chord(&mut ui, KeyCode::End);
    frame(&mut ui);
    assert!(matches!(prop(&ui, "scroll"), InspectValue::Number(n) if n > 0.));
    ui.text_preedit(&TextPreedit::new("x", Some(1..1))?)?;
    frame(&mut ui);
    let session = ui.text_input_state().unwrap().1.session;
    ui.reconcile_children(&root, vec![editor(new.clone())])?;
    frame(&mut ui);
    assert_eq!(ui.children(&root)?[0], id);
    assert_ne!(ui.text_input_state().unwrap().1.session, session);
    assert_eq!(prop(&ui, "scroll"), InspectValue::Number(0.));
    assert_eq!(prop(&ui, "selection"), InspectValue::Text("0..0".into()));
    ui.text_input("new ")?;
    assert_eq!(old.get()?.revision(), snapshot.revision());
    assert_eq!(new.get()?.paragraph(0), Some("new old row"));
    Ok(())
}

#[test]
fn switching_to_a_view_cancels_drag_autoscroll() -> Result {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(300., 140., 1.)?)?;
    let doc = ui.signal(TextDocument::new(&"old row\n".repeat(300))?);
    let edit = Element::new("editor", Document::edit(doc.clone()));
    let root = ui.mount_tree(Element::new("row", Row::new([edit])))?;
    frame(&mut ui);
    let id = ui.children(&root)?[0].clone();
    let [x, y, w, h] = ui.bounds(&id)?.unwrap().values();
    let outside = Point::new(x + w * 0.5, y + h + 24.)?;
    Driver::new(&mut ui).pointer(
        Point::new(x + w * 0.25, y + 24.)?,
        PointerKind::Press(PointerButton::Primary),
    )?;
    Driver::new(&mut ui).pointer(outside, PointerKind::Move)?;
    frame(&mut ui);
    assert!(ui.next_deadline().is_some());
    ui.reconcile_children(
        &root,
        vec![Element::new("editor", Document::view(doc.read_only()))],
    )?;
    frame(&mut ui);
    let scroll = prop(&ui, "scroll");
    let selection = prop(&ui, "selection");
    Driver::new(&mut ui).pointer(outside, PointerKind::Move)?;
    ui.flush(Duration::from_millis(100))?;
    ui.paint()?;
    assert_eq!(prop(&ui, "scroll"), scroll);
    assert_eq!(prop(&ui, "selection"), selection);
    assert!(ui.next_deadline().is_none());
    Ok(())
}

#[test]
fn settled_selection_reports_navigation_edits_and_replacements_once() -> Result {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(300., 140., 1.)?)?;
    let doc = ui.signal(TextDocument::new("abc")?);
    let events = Rc::new(RefCell::new(Vec::new()));
    let changes = events.clone();
    let editor = Document::edit(doc.clone()).on_selection_change(move |s, text, origin| {
        changes
            .borrow_mut()
            .push((origin, s.focus_byte(), text.len()));
        Ok(())
    });
    let id = ui.mount_tree(Element::new("editor", editor))?;
    frame(&mut ui);
    ui.focus(&id)?;
    frame(&mut ui);
    key(&mut ui, KeyCode::ArrowRight);
    frame(&mut ui);
    ui.text_preedit(&TextPreedit::new("x", Some(1..1))?)?;
    frame(&mut ui);
    ui.text_input("x")?;
    frame(&mut ui);
    doc.set(TextDocument::new("replacement")?)?;
    frame(&mut ui);
    frame(&mut ui);
    assert_eq!(
        *events.borrow(),
        [
            (ChangeOrigin::Redescription, 0, 3),
            (ChangeOrigin::User, 1, 3),
            (ChangeOrigin::User, 2, 4),
            (ChangeOrigin::Application, 0, 11),
        ]
    );
    Ok(())
}

#[test]
fn decorations_validate_the_entire_batch() -> Result {
    use DocumentDecoration::*;
    let role = ColorRole::Error;
    let doc = TextDocument::new("åe\u{301}\n")?;
    let batch = |marks| DocumentDecorations::new(&doc, marks);
    for range in [
        0..0,
        0..1,
        3..5,
        0..7,
        5..usize::MAX,
        std::ops::Range { start: 5, end: 2 },
    ] {
        assert_eq!(
            batch(vec![Underline(range.clone(), role)]),
            Err(DecorationError::InvalidRange(range.clone()))
        );
        assert_eq!(
            batch(vec![Strikethrough(range.clone(), role)]),
            Err(DecorationError::InvalidRange(range))
        );
    }
    assert_eq!(
        batch(vec![Gutter(2, role)]),
        Err(DecorationError::InvalidParagraph(2))
    );
    assert_eq!(
        batch(vec![Gutter(1, role), Gutter(1, role)]),
        Err(DecorationError::InvalidParagraph(1))
    );
    assert_eq!(
        batch(vec![Foreground(2..5, role), Foreground(0..5, role)]),
        Err(DecorationError::Overlap(2..5))
    );
    assert_eq!(
        batch(vec![Strikethrough(2..5, role), Strikethrough(0..5, role)]),
        Err(DecorationError::Overlap(2..5))
    );
    for row in [1, 2] {
        let mut marks = vec![LineBackground(row, role)];
        if row == 1 {
            marks.push(LineBackground(row, ColorRole::Primary));
        }
        assert_eq!(batch(marks), Err(DecorationError::InvalidParagraph(row)));
    }
    let marks = batch(vec![
        LineBackground(1, role),
        Foreground(2..5, role),
        Foreground(0..2, role),
        Underline(0..6, role),
        Strikethrough(0..6, role),
        Gutter(1, role),
    ])?;
    assert_eq!(marks.revision(), doc.revision());
    Ok(())
}

fn diagnostic_rects(ui: &mut Runtime) -> Vec<Rect> {
    ui.flush(ui.now()).unwrap();
    let error = Palette::dark().color(ColorRole::Error);
    ui.paint()
        .unwrap()
        .commands()
        .iter()
        .filter_map(|command| match command {
            DrawCommand::FillRect { rect, color } if *color == error => Some(*rect),
            _ => None,
        })
        .collect()
}

#[test]
fn diagnostics_follow_exact_revisions_and_reveal_after_revalidation() -> Result {
    use DocumentDecoration::*;
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(300., 140., 1.)?)?;
    let json = r#"{"å": ?}"#;
    let original = TextDocument::new(json)?;
    let doc = ui.signal(original.clone());
    let controller = DocumentController::new(&ui);
    let diagnostics = |doc: &TextDocument, start, line| {
        DocumentDecorations::new(
            doc,
            [
                Underline(start..start + 1, ColorRole::Error),
                Gutter(line, ColorRole::Error),
                LineBackground(line, ColorRole::Error),
            ],
        )
    };
    let marks = ui.signal(None);
    let id = ui.mount_tree(Element::new(
        "editor",
        Document::edit(doc.clone())
            .line_numbers(true)
            .controller(&controller)
            .decorations(marks.read_only()),
    ))?;
    frame(&mut ui);
    ui.focus(&id)?;
    frame(&mut ui);
    let caret = ui.text_input_state().unwrap().1.caret;
    marks.set(Some(diagnostics(&original, 7, 0)?))?;
    let boxes = diagnostic_rects(&mut ui);
    assert_eq!(boxes.len(), 3);
    assert_eq!(boxes[0].x(), 0.);
    // Strikethrough coexists with underline on the same byte range, merges
    // across adjacent clusters, and draws through the middle of the row even
    // while selected.
    let mut strike_ui = crate::noto_runtime();
    strike_ui.set_viewport(Viewport::new(240., 80., 1.)?)?;
    let strike_doc = TextDocument::new("removed text")?;
    let strike_marks = strike_ui.signal(Some(DocumentDecorations::new(
        &strike_doc,
        [
            Underline(0..7, ColorRole::Error),
            Strikethrough(0..7, ColorRole::Error),
        ],
    )?));
    let strike_id = strike_ui.mount_tree(Element::new(
        "view",
        Document::view(strike_doc).decorations(strike_marks.read_only()),
    ))?;
    frame(&mut strike_ui);
    strike_ui.text_command(&strike_id, TextCommand::SelectAll)?;
    let strike_boxes = diagnostic_rects(&mut strike_ui);
    assert_eq!(
        strike_boxes.len(),
        2,
        "one merged underline and one merged strikethrough"
    );
    assert_eq!(strike_boxes[0].x(), strike_boxes[1].x());
    assert_eq!(strike_boxes[0].width(), strike_boxes[1].width());
    assert!(
        strike_boxes[1].y() < strike_boxes[0].y(),
        "strikethrough sits above underline: strike={:?}, under={:?}",
        strike_boxes[1],
        strike_boxes[0]
    );
    assert!(boxes[0].width() > caret.x());
    assert_eq!(boxes[1].x(), 0.);
    assert!(boxes[2].x() > caret.x());
    assert_eq!(ui.text_input_state().unwrap().1.caret, caret);
    ui.text_preedit(&TextPreedit::new("x", Some(1..1))?)?;
    assert!(diagnostic_rects(&mut ui).is_empty());
    ui.text_preedit(&TextPreedit::new("", None)?)?;
    assert_eq!(diagnostic_rects(&mut ui), boxes);
    ui.text_input("x")?;
    assert!(diagnostic_rects(&mut ui).is_empty());
    chord(&mut ui, KeyCode::KeyZ);
    assert_eq!(diagnostic_rects(&mut ui), boxes);
    marks.set(Some(diagnostics(&TextDocument::new(json)?, 7, 0)?))?;
    assert!(diagnostic_rects(&mut ui).is_empty());
    ui.text_input(&"\n".repeat(80))?;
    let current = doc.get()?;
    assert!(controller.select(&current.revision(), 0, 0)?);
    marks.set(Some(diagnostics(&current, 87, 80)?))?;
    assert!(diagnostic_rects(&mut ui).is_empty());
    assert!(!controller.select(&original.revision(), 7, 8)?);
    assert!(controller.select(&current.revision(), 87, 88)?);
    assert_eq!(diagnostic_rects(&mut ui).len(), 3);
    marks.set(None)?;
    assert!(diagnostic_rects(&mut ui).is_empty());
    Ok(())
}

#[test]
fn backgrounds_span_wrapped_and_empty_paragraphs_and_clip_to_the_viewport() -> Result {
    use DocumentDecoration::LineBackground;
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(145., 250., 1.25)?)?;
    let doc = TextDocument::new("alpha beta gamma delta epsilon zeta\n\nlast")?;
    let marks = ui.signal(Some(DocumentDecorations::new(
        &doc,
        [
            LineBackground(0, ColorRole::Error),
            LineBackground(1, ColorRole::Error),
        ],
    )?));
    ui.mount_tree(Element::new(
        "view",
        Document::view(doc).decorations(marks.read_only()),
    ))?;
    let boxes = diagnostic_rects(&mut ui);
    assert_eq!(boxes.len(), 2);
    let (wrapped, empty) = (boxes[0], boxes[1]);
    assert!(wrapped.height() >= 2. * empty.height());
    assert_eq!(wrapped.y() + wrapped.height(), empty.y());
    assert_eq!(wrapped.x(), 0.);
    assert_eq!(wrapped.width(), empty.width());
    assert!(wrapped.width() > 100. && wrapped.width() < 145.);
    ui.set_viewport(Viewport::new(145., 24., 1.25)?)?;
    let clipped = diagnostic_rects(&mut ui);
    assert_eq!(clipped.len(), 1);
    assert_eq!(clipped[0].height(), 24.);
    Ok(())
}

#[test]
fn decorated_view_wraps_and_skips_empty_lines_and_separators() -> Result {
    use DocumentDecoration::*;
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(135., 250., 1.25)?)?;
    let doc = TextDocument::new("alpha beta gamma delta epsilon\n\nשלום")?;
    let lf = doc.paragraph(0).unwrap().len();
    let marks = ui.signal(None);
    ui.mount_tree(Element::new(
        "editor",
        Document::view(doc.clone()).decorations(marks.read_only()),
    ))?;
    let pixels = |ui: &mut Runtime| {
        ui.flush(ui.now()).unwrap();
        cpu::CpuRenderer::new()
            .render(&ui.paint().unwrap())
            .unwrap()
            .pixels()
            .to_vec()
    };
    let plain = pixels(&mut ui);
    marks.set(Some(DocumentDecorations::new(
        &doc,
        [
            Foreground(0..lf, ColorRole::OnSurface),
            Underline(lf..lf + 2, ColorRole::Error),
            Gutter(0, ColorRole::Error),
        ],
    )?))?;
    assert_eq!(pixels(&mut ui), plain);
    marks.set(Some(DocumentDecorations::new(
        &doc,
        [Foreground(0..5, ColorRole::Primary)],
    )?))?;
    let colored = pixels(&mut ui);
    assert_ne!(colored, plain);
    assert!(
        colored
            .as_chunks::<4>()
            .0
            .iter()
            .zip(plain.as_chunks::<4>().0.iter())
            .all(|(a, b)| a[3] == b[3])
    );
    marks.set(Some(DocumentDecorations::new(
        &doc,
        [Underline(0..doc.len(), ColorRole::Error)],
    )?))?;
    let lines = diagnostic_rects(&mut ui);
    assert!(lines.len() >= 3, "{lines:?}");
    assert!(lines.iter().all(|rect| rect.width() > 0. && rect.x() >= 0.));
    Ok(())
}

#[test]
fn offscreen_tokens_do_not_add_paint_commands() -> Result {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(240., 100., 1.)?)?;
    let doc = TextDocument::new(&"a ".repeat(4000))?;
    let marks = ui.signal(None);
    ui.mount_tree(Element::new(
        "editor",
        Document::view(doc.clone())
            .wrap(false)
            .decorations(marks.read_only()),
    ))?;
    let mut draw = |count| -> std::result::Result<usize, Box<dyn std::error::Error>> {
        let spans = (0..count).flat_map(|i| {
            [
                DocumentDecoration::Foreground(2 * i..2 * i + 1, ColorRole::Primary),
                DocumentDecoration::Underline(2 * i..2 * i + 1, ColorRole::Error),
            ]
        });
        marks.set(Some(DocumentDecorations::new(&doc, spans)?))?;
        ui.flush(ui.now())?;
        Ok(ui.paint()?.commands().len())
    };
    let visible = draw(100)?;
    assert!(visible > draw(0)?);
    assert_eq!(visible, draw(4000)?);
    Ok(())
}

fn completion_index(ui: &Runtime) -> Option<InspectValue> {
    ui.inspect()
        .components
        .into_iter()
        .find(|c| c.key == "editor")?
        .details
        .properties
        .remove("completion_index")
}

#[test]
fn completions_keep_focus_filter_and_undo_only_the_suffix() -> Result {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(300., 160., 1.25)?)?;
    let doc = ui.signal(TextDocument::new("")?);
    let id = ui.mount_tree(Element::new(
        "editor",
        Document::edit(doc.clone()).completion_provider(
            "",
            word_completions(|doc, at, prefix| {
                assert_eq!(doc.len(), at);
                assert_eq!(prefix, "a\u{301}");
                [
                    "unrelated",
                    "a\u{301}",
                    "a\u{301}\n",
                    "a\u{301}\0",
                    "a\u{301}bc",
                    "a\u{301}bc",
                    "a\u{301}de",
                ]
                .map(String::from)
                .to_vec()
            }),
        ),
    ))?;
    frame(&mut ui);
    ui.focus(&id)?;
    ui.text_input("🦀 a\u{301}")?;
    frame(&mut ui);
    assert_eq!(completion_index(&ui), Some(InspectValue::Number(0.)));
    key(&mut ui, KeyCode::ArrowUp);
    assert_eq!(completion_index(&ui), Some(InspectValue::Number(1.)));
    key(&mut ui, KeyCode::ArrowDown);
    key(&mut ui, KeyCode::ArrowDown);
    key(&mut ui, KeyCode::Enter);
    frame(&mut ui);
    assert_eq!(doc.get()?.to_string(), "🦀 a\u{301}de");
    assert_eq!(ui.focused(), Some(id));
    assert_eq!(completion_index(&ui), None);
    chord(&mut ui, KeyCode::KeyZ);
    assert_eq!(doc.get()?.to_string(), "🦀 a\u{301}");
    Ok(())
}

#[test]
fn completions_cancel_and_recheck_authority() -> Result {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(300., 160., 1.)?)?;
    let doc = ui.signal(TextDocument::new("")?);
    let allowed = ui.signal(true);
    let id = ui.mount_tree(Element::new(
        "editor",
        Document::edit(doc.clone())
            .editable(allowed.read_only())
            .completion_provider("", word_completions(|_, _, _| vec!["planet".into()])),
    ))?;
    frame(&mut ui);
    ui.focus(&id)?;
    ui.text_input("pla")?;
    frame(&mut ui);
    key(&mut ui, KeyCode::Backspace);
    frame(&mut ui);
    assert!(completion_index(&ui).is_some());
    key(&mut ui, KeyCode::Escape);
    assert!(completion_index(&ui).is_none());
    assert_eq!(doc.get()?.to_string(), "pl");
    chord(&mut ui, KeyCode::Space);
    frame(&mut ui);
    assert!(completion_index(&ui).is_some());
    ui.text_preedit(&TextPreedit::new("漢", Some(3..3))?)?;
    frame(&mut ui);
    assert!(completion_index(&ui).is_none());
    ui.text_preedit(&TextPreedit::new("", None)?)?;
    frame(&mut ui);
    chord(&mut ui, KeyCode::Space);
    frame(&mut ui);
    assert!(completion_index(&ui).is_some());
    ui.clear_focus();
    frame(&mut ui);
    assert!(completion_index(&ui).is_none());
    ui.focus(&id)?;
    chord(&mut ui, KeyCode::Space);
    frame(&mut ui);
    assert!(completion_index(&ui).is_some());
    allowed.set(false)?;
    key(&mut ui, KeyCode::Enter);
    frame(&mut ui);
    assert_eq!(doc.get()?.to_string(), "pl");
    assert!(completion_index(&ui).is_none());
    allowed.set(true)?;
    frame(&mut ui);
    chord(&mut ui, KeyCode::Space);
    frame(&mut ui);
    assert!(completion_index(&ui).is_some());
    doc.set(TextDocument::new("external")?)?;
    frame(&mut ui);
    assert!(completion_index(&ui).is_none());
    assert_eq!(doc.get()?.to_string(), "external");
    Ok(())
}

#[test]
fn completions_use_the_visible_row_above_the_caret_and_yield_in_tiny_views() -> Result {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(185., 117., 1.)?)?;
    let doc = ui.signal(TextDocument::new("")?);
    let id = ui.mount_tree(Element::new(
        "editor",
        Document::edit(doc.clone()).completion_provider(
            "",
            word_completions(|_, _, _| vec!["blue".into(), "black".into()]),
        ),
    ))?;
    frame(&mut ui);
    ui.focus(&id)?;
    ui.text_input("\n\n\n\n\n\n\n\n\n\nbl")?;
    frame(&mut ui);
    let caret = ui.text_input_state().unwrap().1.caret;
    assert!(caret.y() > 65.);
    Driver::new(&mut ui).click_at(Point::new(45., caret.y() - 10.)?)?;
    assert!(doc.get()?.to_string().ends_with("black"));
    assert_eq!(ui.focused(), Some(id));
    ui.set_viewport(Viewport::new(150., 26., 1.)?)?;
    frame(&mut ui);
    ui.text_input(" bl")?;
    frame(&mut ui);
    assert!(completion_index(&ui).is_none());
    key(&mut ui, KeyCode::Enter);
    assert!(doc.get()?.to_string().ends_with(" bl\n"));
    Ok(())
}

#[test]
fn completions_fit_large_previews_without_truncating_the_edit() -> Result {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(220., 120., 1.25)?)?;
    let doc = ui.signal(TextDocument::new("")?);
    let id = ui.mount_tree(Element::new(
        "editor",
        Document::edit(doc.clone())
            .completion_provider("", word_completions(|_, _, _| vec!["a".repeat(4096)])),
    ))?;
    frame(&mut ui);
    ui.focus(&id)?;
    ui.text_input("a")?;
    frame(&mut ui);
    assert!(completion_index(&ui).is_some());
    key(&mut ui, KeyCode::Enter);
    frame(&mut ui);
    assert_eq!(doc.get()?.len(), 4096);
    Ok(())
}

#[test]
fn completions_follow_the_visible_window_and_drop_on_redescription() -> Result {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(280., 85., 1.)?)?;
    let doc = ui.signal(TextDocument::new("")?);
    let editor = || {
        Element::new(
            "editor",
            Document::edit(doc.clone()).completion_provider(
                "",
                word_completions(|_, _, prefix| {
                    assert!(prefix.is_empty());
                    (0..10).map(|i| format!("choice{i}")).collect()
                }),
            ),
        )
    };
    let root = ui.mount_tree(Element::new("row", Row::new([editor()])))?;
    frame(&mut ui);
    let id = ui.children(&root)?[0].clone();
    ui.focus(&id)?;
    frame(&mut ui);
    chord(&mut ui, KeyCode::Space);
    frame(&mut ui);
    assert!(completion_index(&ui).is_some());
    ui.reconcile_children(&root, vec![editor()])?;
    frame(&mut ui);
    assert_eq!(ui.focused(), Some(id));
    assert!(completion_index(&ui).is_none());
    chord(&mut ui, KeyCode::Space);
    frame(&mut ui);
    let mut d = Driver::new(&mut ui);
    d.key(KeyCode::ArrowUp)?;
    assert_eq!(
        completion_index(d.runtime()),
        Some(InspectValue::Number(7.))
    );
    d.key(KeyCode::Enter)?;
    assert_eq!(doc.get()?.to_string(), "choice7");
    Ok(())
}

#[test]
fn completions_refresh_exposed_triggers_only_while_open() -> Result {
    for (ch, dismiss) in [('.', false), ('.', true), ('\n', false)] {
        let mut ui = crate::noto_runtime();
        ui.set_viewport(Viewport::new(340., 160., 1.)?)?;
        let doc = ui.signal(TextDocument::new("")?);
        let id = ui.mount_tree(Element::new(
            "editor",
            Document::edit(doc.clone()).completion_provider(".\n", move |snapshot, at, trigger| {
                let names: &[&str] = if at == 4 {
                    assert_eq!(trigger, CompletionTrigger::Character(ch));
                    &["left", "right"]
                } else {
                    assert_eq!(trigger, CompletionTrigger::Word);
                    &["right"]
                };
                names
                    .iter()
                    .map(|&name| {
                        DocumentCompletion::new(snapshot, 4..at, name, name, name.len()).unwrap()
                    })
                    .collect()
            }),
        ))?;
        frame(&mut ui);
        ui.focus(&id)?;
        let prefix = format!("out{ch}");
        ui.text_input(&prefix)?;
        frame(&mut ui);
        ui.text_input("r")?;
        frame(&mut ui);
        assert!(completion_index(&ui).is_some());
        let mut driver = Driver::new(&mut ui);
        if dismiss {
            driver.key(KeyCode::Escape)?;
        }
        driver.key(KeyCode::Backspace)?;
        assert_eq!(doc.get()?.to_string(), prefix);
        if dismiss {
            assert!(completion_index(driver.runtime()).is_none());
        } else {
            driver.key(KeyCode::ArrowDown)?;
            assert_eq!(
                completion_index(driver.runtime()),
                Some(InspectValue::Number(1.))
            );
            driver.key(KeyCode::Enter)?;
            assert_eq!(doc.get()?.to_string(), format!("{prefix}right"));
        }
    }
    Ok(())
}

#[test]
fn completions_navigate_beyond_eight_independently_of_visible_rows() -> Result {
    use std::num::NonZeroU8;
    for (height, cap, down, click_row, expected) in [
        (85., None, 8, None, "slew"),
        (85., Some(10), 9, None, "sah"),
        (400., Some(2), 8, Some(1), "slew"),
        (400., None, 8, Some(0), "sr"),
    ] {
        let mut ui = crate::noto_runtime();
        ui.set_viewport(Viewport::new(340., height, 1.)?)?;
        let doc = ui.signal(TextDocument::new("")?);
        let mut editor = Document::edit(doc.clone())
            .completion_provider(
                "",
                word_completions(|_, _, _| {
                    [
                        "sr", "sin", "sqrt", "sum", "sign", "sub", "step", "scale", "slew", "sah",
                    ]
                    .map(String::from)
                    .to_vec()
                }),
            )
            .completion_limit(NonZeroU8::new(10).unwrap());
        if let Some(rows) = cap {
            editor = editor.completion_visible_rows(NonZeroU8::new(rows).unwrap());
        }
        let id = ui.mount_tree(Element::new("editor", editor))?;
        frame(&mut ui);
        ui.focus(&id)?;
        ui.text_input("out = s")?;
        frame(&mut ui);
        let mut driver = Driver::new(&mut ui);
        for _ in 0..down {
            driver.key(KeyCode::ArrowDown)?;
        }
        if let Some(row) = click_row {
            let caret = driver.runtime().text_input_state().unwrap().1.caret;
            let y =
                caret.y() + caret.height() + (row as f32 + 0.5) * (caret.height().max(18.) + 6.);
            driver.click_at(Point::new(caret.x() + 10., y)?)?;
        } else {
            driver.key(KeyCode::Enter)?;
        }
        assert_eq!(doc.get()?.to_string(), format!("out = {expected}"));
    }
    Ok(())
}

#[test]
fn completions_request_members_immediately_on_an_opted_in_character() -> Result {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(340., 160., 1.)?)?;
    let doc = ui.signal(TextDocument::new("src v = lfo-1")?);
    let id = ui.mount_tree(Element::new(
        "editor",
        Document::edit(doc.clone()).completion_provider(".", |snapshot, at, trigger| {
            assert_eq!(trigger, CompletionTrigger::Character('.'));
            assert_eq!(snapshot.to_string(), "src v = lfo-1.");
            assert_eq!(at, snapshot.len());
            vec![DocumentCompletion::new(snapshot, at..at, "out", "out", 3).unwrap()]
        }),
    ))?;
    frame(&mut ui);
    ui.focus(&id)?;
    key(&mut ui, KeyCode::End);
    frame(&mut ui);
    ui.text_input(".")?;
    frame(&mut ui);
    assert!(completion_index(&ui).is_some());
    key(&mut ui, KeyCode::Enter);
    frame(&mut ui);
    assert_eq!(doc.get()?.to_string(), "src v = lfo-1.out");
    assert_eq!(ui.focused(), Some(id));
    chord(&mut ui, KeyCode::KeyZ);
    assert_eq!(doc.get()?.to_string(), "src v = lfo-1.");
    Ok(())
}

#[test]
fn completions_replace_whole_token_and_restore_both_carets() -> Result {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(340., 160., 1.25)?)?;
    let head = "π 🦀\n";
    let doc = ui.signal(TextDocument::new(&format!("{head}phax"))?);
    let changes = Rc::new(RefCell::new(Vec::new()));
    let log = changes.clone();
    let id = ui.mount_tree(Element::new(
        "editor",
        Document::edit(doc.clone())
            .completion_provider(".", move |snapshot, at, trigger| {
                assert_eq!(trigger, CompletionTrigger::Explicit);
                assert_eq!(at, head.len() + 3);
                vec![
                    DocumentCompletion::new(
                        snapshot,
                        at - 3..at + 1,
                        "phasor(rate[, sync])",
                        "phasor()",
                        7,
                    )
                    .unwrap(),
                ]
            })
            .on_change(move |change, _| {
                log.borrow_mut().push(change.clone());
                Ok(())
            }),
    ))?;
    frame(&mut ui);
    ui.focus(&id)?;
    chord(&mut ui, KeyCode::End);
    key(&mut ui, KeyCode::ArrowLeft);
    frame(&mut ui);
    chord(&mut ui, KeyCode::Space);
    frame(&mut ui);
    assert!(completion_index(&ui).is_some());
    assert!(changes.borrow().is_empty());
    key(&mut ui, KeyCode::Enter);
    frame(&mut ui);
    let caret = |n: usize| InspectValue::Text(format!("{n}..{n}"));
    assert_eq!(doc.get()?.to_string(), format!("{head}phasor()"));
    assert_eq!(prop(&ui, "selection"), caret(head.len() + 7));
    assert_eq!(changes.borrow().len(), 1);
    assert_eq!(changes.borrow()[0].removed, head.len()..head.len() + 4);
    assert_eq!(changes.borrow()[0].inserted, head.len()..head.len() + 8);
    chord(&mut ui, KeyCode::KeyZ);
    frame(&mut ui);
    assert_eq!(doc.get()?.to_string(), format!("{head}phax"));
    assert_eq!(prop(&ui, "selection"), caret(head.len() + 3));
    ui.key_input(KeyCode::ShiftLeft, KeyAction::Press)?;
    chord(&mut ui, KeyCode::KeyZ);
    ui.key_input(KeyCode::ShiftLeft, KeyAction::Release)?;
    frame(&mut ui);
    assert_eq!(prop(&ui, "selection"), caret(head.len() + 7));
    assert_eq!(doc.get()?.to_string(), format!("{head}phasor()"));
    assert_eq!(ui.focused(), Some(id));
    Ok(())
}

#[test]
fn completions_reject_invalid_positions_and_check_joined_graphemes() -> Result {
    let doc = TextDocument::new("éa\u{301}")?;
    for range in [
        1..2,
        2..3,
        0..usize::MAX,
        std::ops::Range { start: 2, end: 0 },
    ] {
        assert!(
            matches!(DocumentCompletion::new(&doc, range.clone(), "x","x",1),
            Err(CompletionError::InvalidRange(r)) if r==range)
        );
    }
    for (text, offset) in [("é", 1), ("e\u{301}", 1), ("a", usize::MAX), ("\u{301}", 0)] {
        assert!(
            matches!(DocumentCompletion::new(&doc,2..2,"letter",text,offset),
            Err(CompletionError::InvalidCaret(n)) if n==offset)
        );
    }
    for label in ["  ", "a\nb", "x\u{2028}"] {
        assert!(matches!(
            DocumentCompletion::new(&doc, 0..0, label, "a", 1),
            Err(CompletionError::InvalidLabel)
        ));
    }
    assert!(matches!(
        DocumentCompletion::new(&doc, 0..0, "x", "\0", 1),
        Err(CompletionError::Document(TextDocumentError::InvalidText))
    ));
    assert_eq!(doc.to_string(), "éa\u{301}");
    Ok(())
}

#[test]
fn completions_skip_foreign_revisions_and_recheck_permission_before_acceptance() -> Result {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(340., 160., 1.)?)?;
    let doc = ui.signal(TextDocument::new("x")?);
    let allowed = ui.signal(true);
    let stale = DocumentCompletion::new(&TextDocument::new("ax")?, 0..2, "foreign", "other", 5)?;
    let id = ui.mount_tree(Element::new(
        "editor",
        Document::edit(doc.clone())
            .editable(allowed.read_only())
            .completion_provider(".", move |snapshot, at, trigger| {
                assert_eq!(trigger, CompletionTrigger::Word);
                assert_eq!(at, 1);
                vec![
                    stale.clone(),
                    DocumentCompletion::new(snapshot, 0..2, "alpha", "alpha", 5).unwrap(),
                ]
            }),
    ))?;
    frame(&mut ui);
    ui.focus(&id)?;
    ui.text_input("a")?;
    frame(&mut ui);
    key(&mut ui, KeyCode::ArrowDown);
    assert_eq!(completion_index(&ui), Some(InspectValue::Number(0.)));
    allowed.set(false)?;
    key(&mut ui, KeyCode::Enter);
    frame(&mut ui);
    assert_eq!(doc.get()?.to_string(), "ax");
    assert_eq!(ui.focused(), Some(id));
    assert!(completion_index(&ui).is_none());
    Ok(())
}

#[test]
fn completions_invalid_range_leaves_the_focused_editor_untouched() -> Result {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(340., 160., 1.)?)?;
    let doc = ui.signal(TextDocument::new("🦀")?);
    let revision = doc.get()?.revision();
    let id = ui.mount_tree(Element::new(
        "editor",
        Document::edit(doc.clone()).completion_provider("", |snapshot, _, trigger| {
            assert_eq!(trigger, CompletionTrigger::Explicit);
            let invalid = DocumentCompletion::new(snapshot, 1..2, "bad", "x", 1);
            assert!(matches!(invalid, Err(CompletionError::InvalidRange(_))));
            invalid.into_iter().collect()
        }),
    ))?;
    frame(&mut ui);
    ui.focus(&id)?;
    frame(&mut ui);
    let selection = prop(&ui, "selection");
    chord(&mut ui, KeyCode::Space);
    frame(&mut ui);
    assert_eq!(doc.get()?.revision(), revision);
    assert_eq!(prop(&ui, "selection"), selection);
    assert_eq!(ui.focused(), Some(id));
    assert!(completion_index(&ui).is_none());
    Ok(())
}

#[test]
fn completions_word_adapter_rejects_blanks_and_carets_inside_joined_graphemes() -> Result {
    for (initial, word) in [("", "   "), ("\n\u{301}", "a")] {
        let mut ui = crate::noto_runtime();
        ui.set_viewport(Viewport::new(340., 160., 1.)?)?;
        let doc = ui.signal(TextDocument::new(initial)?);
        let id = ui.mount_tree(Element::new(
            "editor",
            Document::edit(doc.clone()).completion_provider(
                "",
                word_completions(move |_, _, prefix| {
                    assert!(prefix.is_empty());
                    vec![word.into()]
                }),
            ),
        ))?;
        frame(&mut ui);
        ui.focus(&id)?;
        if !initial.is_empty() {
            key(&mut ui, KeyCode::ArrowRight);
        }
        frame(&mut ui);
        let before = prop(&ui, "selection");
        chord(&mut ui, KeyCode::Space);
        frame(&mut ui);
        assert!(completion_index(&ui).is_none());
        assert_eq!(doc.get()?.to_string(), initial);
        assert_eq!(prop(&ui, "selection"), before);
    }
    Ok(())
}

#[test]
fn completions_no_room_dismisses_instead_of_refreshing_or_reopening() -> Result {
    let mut ui = crate::noto_runtime();
    let large = Viewport::new(340., 160., 1.)?;
    let small = Viewport::new(340., 26., 1.)?;
    ui.set_viewport(small)?;
    let doc = ui.signal(TextDocument::new("")?);
    let calls = Rc::new(RefCell::new(Vec::new()));
    let log = calls.clone();
    let id = ui.mount_tree(Element::new(
        "editor",
        Document::edit(doc.clone()).completion_provider(
            "",
            word_completions(move |_, _, prefix| {
                log.borrow_mut().push(prefix.to_owned());
                vec!["print".to_owned()]
            }),
        ),
    ))?;
    frame(&mut ui);
    ui.focus(&id)?;
    ui.text_input("pri")?;
    frame(&mut ui);
    assert!(completion_index(&ui).is_none());
    key(&mut ui, KeyCode::Backspace);
    frame(&mut ui);
    assert_eq!(*calls.borrow(), ["pri"]);
    ui.set_viewport(large)?;
    frame(&mut ui);
    assert!(completion_index(&ui).is_none());
    chord(&mut ui, KeyCode::Space);
    frame(&mut ui);
    assert!(completion_index(&ui).is_some());
    ui.set_viewport(small)?;
    frame(&mut ui);
    ui.set_viewport(large)?;
    frame(&mut ui);
    assert!(completion_index(&ui).is_none());
    assert_eq!(doc.get()?.to_string(), "pr");
    Ok(())
}

#[test]
fn completions_page_navigation_scroll_and_selection_dismiss() -> Result {
    for shift in [false, true] {
        for code in [KeyCode::PageUp, KeyCode::PageDown] {
            let mut ui = crate::noto_runtime();
            ui.set_viewport(Viewport::new(300., 120., 1.)?)?;
            let doc = ui.signal(TextDocument::new(&"\n".repeat(80))?);
            let revision = doc.get()?.revision();
            let id = ui.mount_tree(Element::new(
                "editor",
                Document::edit(doc.clone())
                    .completion_provider("", word_completions(|_, _, _| vec!["print".into()])),
            ))?;
            frame(&mut ui);
            ui.focus(&id)?;
            if code == KeyCode::PageUp {
                chord(&mut ui, KeyCode::End);
            }
            frame(&mut ui);
            let open = |ui: &mut Runtime| {
                chord(ui, KeyCode::Space);
                frame(ui);
                assert!(completion_index(ui).is_some());
            };
            open(&mut ui);
            if shift {
                ui.key_input(KeyCode::ShiftLeft, KeyAction::Press)?;
            }
            key(&mut ui, code);
            if shift {
                ui.key_input(KeyCode::ShiftLeft, KeyAction::Release)?;
            }
            frame(&mut ui);
            assert!(completion_index(&ui).is_none());
            key(&mut ui, KeyCode::Escape);
            open(&mut ui);
            Driver::new(&mut ui).pointer(
                Point::new(100., 70.)?,
                PointerKind::Scroll(Point::new(0., 60.)?),
            )?;
            frame(&mut ui);
            assert!(completion_index(&ui).is_none());
            open(&mut ui);
            ui.text_command(&id, TextCommand::SelectAll)?;
            frame(&mut ui);
            assert!(completion_index(&ui).is_none());
            assert_eq!(doc.get()?.revision(), revision);
        }
    }
    Ok(())
}

#[test]
fn completions_same_text_moves_only_caret_and_multiline_edit_undo_restores_it() -> Result {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(320., 180., 1.)?)?;
    let doc = ui.signal(TextDocument::new("ab")?);
    let changes = Rc::new(RefCell::new(Vec::new()));
    let log = changes.clone();
    let id = ui.mount_tree(Element::new(
        "editor",
        Document::edit(doc.clone())
            .completion_provider("", |snapshot, at, _| {
                let (text, offset) = if at == 0 { ("ab", 1) } else { ("a\n\té()", 6) };
                vec![DocumentCompletion::new(snapshot, 0..2, "call", text, offset).unwrap()]
            })
            .on_change(move |change, _| {
                log.borrow_mut().push(change.kind);
                Ok(())
            }),
    ))?;
    frame(&mut ui);
    ui.focus(&id)?;
    chord(&mut ui, KeyCode::Space);
    frame(&mut ui);
    key(&mut ui, KeyCode::Enter);
    frame(&mut ui);
    chord(&mut ui, KeyCode::KeyZ);
    frame(&mut ui);
    assert!(changes.borrow().is_empty());
    assert_eq!(prop(&ui, "selection"), InspectValue::Text("1..1".into()));
    chord(&mut ui, KeyCode::Space);
    frame(&mut ui);
    let caret = ui.text_input_state().unwrap().1.caret;
    Driver::new(&mut ui).click_at(Point::new(45., caret.y() + caret.height() + 8.)?)?;
    assert_eq!(doc.get()?.to_string(), "a\n\té()");
    assert_eq!(prop(&ui, "selection"), InspectValue::Text("6..6".into()));
    chord(&mut ui, KeyCode::KeyZ);
    frame(&mut ui);
    assert_eq!(doc.get()?.to_string(), "ab");
    assert_eq!(prop(&ui, "selection"), InspectValue::Text("1..1".into()));
    assert_eq!(*changes.borrow(), [ChangeKind::Edit, ChangeKind::Undo]);
    Ok(())
}

#[test]
fn completions_trigger_precedence_ime_and_read_only_requests() -> Result {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(300., 160., 1.)?)?;
    let doc = ui.signal(TextDocument::new("")?);
    let allowed = ui.signal(true);
    let calls = Rc::new(RefCell::new(Vec::new()));
    let log = calls.clone();
    let id = ui.mount_tree(Element::new(
        "editor",
        Document::edit(doc.clone())
            .editable(allowed.read_only())
            .completion_provider("_", move |_, _, trigger| {
                log.borrow_mut().push(trigger);
                Vec::new()
            }),
    ))?;
    frame(&mut ui);
    ui.focus(&id)?;
    ui.text_input("_")?;
    frame(&mut ui);
    ui.text_preedit(&TextPreedit::new("漢", Some(3..3))?)?;
    frame(&mut ui);
    ui.text_input("漢")?;
    frame(&mut ui);
    assert_eq!(doc.get()?.to_string(), "_漢");
    allowed.set(false)?;
    frame(&mut ui);
    chord(&mut ui, KeyCode::Space);
    frame(&mut ui);
    assert_eq!(*calls.borrow(), [CompletionTrigger::Character('_')]);
    Ok(())
}

#[test]
fn fixed_decorations_replace_a_binding_and_follow_the_exact_revision() -> Result {
    let mut ui = crate::noto_runtime();
    ui.set_clipboard(Memory::default())?;
    ui.set_viewport(Viewport::new(300., 140., 1.)?)?;
    let original = TextDocument::new("hello")?;
    let batch = DocumentDecorations::new(
        &original,
        [DocumentDecoration::LineBackground(0, ColorRole::Error)],
    )?;
    let live = ui.signal(None);
    let view = || Document::view(original.clone());
    let root = ui.mount_tree(Element::new(
        "root",
        Container::new(Element::new(
            "code",
            view()
                .fixed_decorations(batch.clone())
                .decorations(live.read_only()),
        )),
    ))?;
    assert!(diagnostic_rects(&mut ui).is_empty());
    live.set(Some(batch.clone()))?;
    let expected = diagnostic_rects(&mut ui);
    assert_eq!(expected.len(), 1);
    ui.reconcile_children(
        &root,
        vec![Element::new(
            "code",
            view()
                .decorations(live.read_only())
                .fixed_decorations(batch.clone()),
        )],
    )?;
    assert_eq!(diagnostic_rects(&mut ui), expected);
    live.set(None)?;
    assert_eq!(ui.flush(ui.now())?.components_updated, 0);
    assert_eq!(diagnostic_rects(&mut ui), expected);
    let id = ui.children(&root)?[0].clone();
    ui.focus(&id)?;
    ui.text_command(&id, TextCommand::SelectAll)?;
    ui.text_command(&id, TextCommand::Copy)?;
    assert_eq!(ui.clipboard_text()?, "hello");
    ui.reconcile_children(&root, vec![Element::new("code", view())])?;
    assert!(diagnostic_rects(&mut ui).is_empty());
    ui.reconcile_children(
        &root,
        vec![Element::new(
            "code",
            Document::view(TextDocument::new("hello")?).fixed_decorations(batch),
        )],
    )?;
    assert!(diagnostic_rects(&mut ui).is_empty());
    Ok(())
}

#[test]
fn fixed_decorations_hide_during_composition_and_return_on_undo() -> Result {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(300., 140., 1.)?)?;
    let original = TextDocument::new("hello")?;
    let batch = DocumentDecorations::new(
        &original,
        [DocumentDecoration::LineBackground(0, ColorRole::Error)],
    )?;
    let doc = ui.signal(original);
    let id = ui.mount_tree(Element::new(
        "editor",
        Document::edit(doc).fixed_decorations(batch),
    ))?;
    frame(&mut ui);
    ui.focus(&id)?;
    let marks = diagnostic_rects(&mut ui);
    assert_eq!(marks.len(), 1);
    ui.text_preedit(&TextPreedit::new("x", Some(1..1))?)?;
    assert!(diagnostic_rects(&mut ui).is_empty());
    ui.text_preedit(&TextPreedit::new("", None)?)?;
    assert_eq!(diagnostic_rects(&mut ui), marks);
    ui.text_input("x")?;
    assert!(diagnostic_rects(&mut ui).is_empty());
    chord(&mut ui, KeyCode::KeyZ);
    assert_eq!(diagnostic_rects(&mut ui), marks);
    Ok(())
}

/// What is typed inside a joined character continues where it ended, though
/// the caret can only rest at the character's start.
#[test]
fn typing_continues_inside_a_character_it_joined() -> Result {
    let (ra, ka, virama, ya, saa) = ("\u{930}", "\u{915}", "\u{94d}", "\u{92f}", "\u{938}\u{93e}");
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(300., 140., 1.)?)?;
    let signal = ui.signal(TextDocument::new(&format!("a\n{ra}{saa}"))?);
    let id = ui.mount_tree(Element::new("editor", Document::edit(signal.clone())))?;
    frame(&mut ui);
    ui.focus(&id)?;
    frame(&mut ui);
    for code in [KeyCode::ArrowDown, KeyCode::Home, KeyCode::ArrowRight] {
        key(&mut ui, code);
        frame(&mut ui);
    }
    let text = || signal.get().map(|doc| doc.to_string());
    for part in [ka, virama, ya] {
        ui.text_input(part)?;
        frame(&mut ui);
    }
    assert_eq!(text()?, format!("a\n{ra}{ka}{virama}{ya}{saa}"));
    chord(&mut ui, KeyCode::KeyZ);
    frame(&mut ui);
    ui.text_input(ra)?;
    frame(&mut ui);
    assert_eq!(text()?, format!("a\n{ra}{ka}{virama}{ra}{saa}"));
    chord(&mut ui, KeyCode::KeyZ);
    frame(&mut ui);
    // Moving away and back leaves the inside of the joined character.
    key(&mut ui, KeyCode::ArrowRight);
    key(&mut ui, KeyCode::ArrowLeft);
    ui.text_input("x")?;
    frame(&mut ui);
    assert_eq!(text()?, format!("a\n{ra}x{ka}{virama}{saa}"));
    Ok(())
}
#[test]
fn layout_edits_continue_inside_a_character_they_joined() -> Result {
    let mut layout = DocumentLayout::new(TextDocument::new("\u{930}\u{938}\u{93e}")?);
    layout.select(3, 3)?;
    let mut text = String::new();
    for part in ["\u{915}", "\u{94d}", "\u{92f}"] {
        text = layout.replace_selection(part)?.0.to_string();
    }
    assert_eq!(text, "\u{930}\u{915}\u{94d}\u{92f}\u{938}\u{93e}");
    Ok(())
}
#[test]
fn completions_wait_while_typing_is_inside_a_joined_character() -> Result {
    let (woman, laptop, joiner) = ("\u{1f469}", "\u{1f4bb}", "\u{200d}");
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(300., 160., 1.)?)?;
    let doc = ui.signal(TextDocument::new(&format!("{woman}{laptop}"))?);
    let provider = |doc: &TextDocument, at: usize, _: CompletionTrigger| {
        vec![DocumentCompletion::new(doc, at..at, "offer", "offer", 5).unwrap()]
    };
    let editor = Document::edit(doc).completion_provider("", provider);
    let id = ui.mount_tree(Element::new("editor", editor))?;
    frame(&mut ui);
    ui.focus(&id)?;
    key(&mut ui, KeyCode::ArrowRight);
    ui.text_input(joiner)?;
    frame(&mut ui);
    chord(&mut ui, KeyCode::Space);
    frame(&mut ui);
    assert!(completion_index(&ui).is_none());
    key(&mut ui, KeyCode::End);
    chord(&mut ui, KeyCode::Space);
    frame(&mut ui);
    assert!(completion_index(&ui).is_some());
    Ok(())
}

#[test]
fn completions_draw_optional_icons_aligned_without_affecting_deduplication_or_insertion() -> Result
{
    use pert_ui::{Density, DrawCommand, FontData, Icon, MetricRole, ThemeMode};
    use std::num::NonZeroU8;

    let row_masks = |scene: &pert_ui::DisplayList, y_min: f32, y_max: f32| -> Vec<f32> {
        let mut xs: Vec<f32> = scene
            .commands()
            .iter()
            .filter_map(|cmd| match cmd {
                DrawCommand::DrawMask { rect, .. }
                    if rect.center().y() >= y_min && rect.center().y() < y_max =>
                {
                    Some(rect.x())
                }
                _ => None,
            })
            .collect();
        xs.sort_by(f32::total_cmp);
        xs
    };

    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        let mut ui = crate::noto_runtime();
        ui.theme().set_mode(mode)?;
        ui.set_viewport(Viewport::new(320., 160., 1.)?)?;

        // Build an iconless reference scene and an icon-bearing scene.
        let doc_plain = ui.signal(TextDocument::new("")?);
        let id_plain = ui.mount_tree(Element::new(
            "editor",
            Document::edit(doc_plain).completion_provider(".", |snapshot, at, _| {
                vec![
                    DocumentCompletion::new(snapshot, at..at, "alpha", "alpha()", 6).unwrap(),
                    DocumentCompletion::new(snapshot, at..at, "beta", "beta", 4).unwrap(),
                ]
            }),
        ))?;
        frame(&mut ui);
        ui.focus(&id_plain)?;
        ui.text_input("x.")?;
        frame(&mut ui);
        let plain_scene = ui.paint()?;
        let plain_masks = plain_scene.masks().len();

        let mut ui = crate::noto_runtime();
        ui.theme().set_mode(mode)?;
        ui.set_viewport(Viewport::new(320., 160., 1.)?)?;
        let custom_font = ui
            .fonts()
            .register(FontData::from_static(pert_ui_noto::SANS))?;
        let custom = ui.fonts().icon_glyph(custom_font, 'f')?;
        let doc = ui.signal(TextDocument::new("")?);
        let id = ui.mount_tree(Element::new(
            "editor",
            Document::edit(doc.clone())
                .completion_visible_rows(NonZeroU8::new(2).unwrap())
                .completion_provider(".", move |snapshot, at, _| {
                    vec![
                        DocumentCompletion::new(snapshot, at..at, "alpha", "alpha()", 6)
                            .unwrap()
                            .icon(custom.clone()),
                        // Duplicate label with a different icon must still be deduplicated.
                        DocumentCompletion::new(snapshot, at..at, "alpha", "dup", 3)
                            .unwrap()
                            .icon(Icon::Settings),
                        DocumentCompletion::new(snapshot, at..at, "beta", "beta", 4).unwrap(),
                        DocumentCompletion::new(snapshot, at..at, "gamma", "gamma", 5).unwrap(),
                    ]
                }),
        ))?;
        frame(&mut ui);
        ui.focus(&id)?;
        ui.text_input("x.")?;
        frame(&mut ui);
        let caret = ui.text_input_state().unwrap().1.caret;
        let icon_scene = ui.paint()?;
        assert!(
            icon_scene.masks().len() > plain_masks,
            "completion icon should add a rasterized mask ({mode:?})"
        );

        // Verify BOTH row 0 ("alpha", icon + label) and row 1 ("beta", iconless label)
        // start their label masks at the exact same x = caret.x + 1 + 6 + IconSize + IconGap.
        let metrics = ui.theme().metrics(Density::Standard)?;
        let expected_slot =
            metrics.metric(MetricRole::IconSize) + metrics.metric(MetricRole::IconGap);
        let row_h = caret
            .height()
            .max(metrics.metric(MetricRole::IconSize).max(18.))
            + 6.;
        let top = caret.y() + caret.height();
        let row0_xs = row_masks(&icon_scene, top, top + row_h);
        let row1_xs = row_masks(&icon_scene, top + row_h, top + 2. * row_h);
        assert_eq!(
            row0_xs.len(),
            2,
            "row 0 should draw icon + label ({mode:?})"
        );
        assert_eq!(row1_xs.len(), 1, "row 1 should draw label only ({mode:?})");
        let expected_label_x = caret.x() + 1. + 6. + expected_slot;
        assert!(
            (row0_xs[1] - expected_label_x).abs() < 2.0
                && (row1_xs[0] - expected_label_x).abs() < 2.0
                && (row0_xs[1] - row1_xs[0]).abs() < 0.5,
            "both rows must align labels at {expected_label_x}: row0={row0_xs:?}, row1={row1_xs:?}"
        );

        // Scrolling past row 0 keeps the reserved icon column stable for iconless rows.
        Driver::new(&mut ui).key(KeyCode::ArrowDown)?;
        assert_eq!(completion_index(&ui), Some(InspectValue::Number(1.)));
        Driver::new(&mut ui).key(KeyCode::ArrowDown)?;
        assert_eq!(completion_index(&ui), Some(InspectValue::Number(2.)));
        let scrolled_scene = ui.paint()?;
        let scrolled_row1_xs = row_masks(&scrolled_scene, top + row_h, top + 2. * row_h);
        assert_eq!(scrolled_row1_xs.len(), 1);
        assert!(
            (scrolled_row1_xs[0] - expected_label_x).abs() < 2.0,
            "scrolling icon row offscreen must preserve label indent: {scrolled_row1_xs:?}"
        );

        // Wrap back to "alpha" and confirm acceptance inserts strictly "alpha()" without icons.
        Driver::new(&mut ui).key(KeyCode::ArrowDown)?;
        assert_eq!(completion_index(&ui), Some(InspectValue::Number(0.)));
        Driver::new(&mut ui).key(KeyCode::Enter)?;
        assert_eq!(doc.get()?.to_string(), "x.alpha()");
        ui.text_input("1")?;
        assert_eq!(doc.get()?.to_string(), "x.alpha(1)");
    }

    // Narrow viewport (width 42 -> 42 - 14 - 22 = 6 < 24): popup still opens, drops the
    // icon column and paints a readable label mask starting at caret.x + 1 + 6.
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(42., 120., 1.)?)?;
    let doc = ui.signal(TextDocument::new("")?);
    let id = ui.mount_tree(Element::new(
        "editor",
        Document::edit(doc).completion_provider(".", |snapshot, at, _| {
            vec![
                DocumentCompletion::new(snapshot, at..at, "very_long_identifier", "x", 1)
                    .unwrap()
                    .icon(Icon::Info),
            ]
        }),
    ))?;
    frame(&mut ui);
    ui.focus(&id)?;
    ui.text_input(".")?;
    frame(&mut ui);
    assert_eq!(completion_index(&ui), Some(InspectValue::Number(0.)));
    let caret = ui.text_input_state().unwrap().1.caret;
    let narrow_scene = ui.paint()?;
    let top = caret.y() + caret.height();
    let narrow_xs = row_masks(&narrow_scene, top, top + 40.);
    assert_eq!(
        narrow_xs.len(),
        1,
        "narrow popup should suppress icon and keep one readable label mask: {narrow_xs:?}"
    );
    Ok(())
}

/// A drag ends with the binding it started on, also when the next one cannot be
/// read.
#[test]
fn a_document_rebound_to_another_runtime_releases_the_pointer() -> Result {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(300., 140., 1.)?)?;
    let doc = ui.signal(TextDocument::new(&"row\n".repeat(50))?);
    let foreign = crate::noto_runtime().signal(TextDocument::new("other")?);
    let editor = |doc: &Signal<TextDocument>| Document::edit(doc.clone()).key("editor");
    let root = ui.mount_tree(Row::new([editor(&doc)]).key("row"))?;
    frame(&mut ui);
    let mut driver = Driver::new(&mut ui);
    driver.pointer(
        Point::new(60., 40.)?,
        PointerKind::Press(PointerButton::Primary),
    )?;
    ui.pointer_input(PointerEvent::new(Point::new(60., 170.)?, PointerKind::Move))?;
    assert!(ui.interaction_state().pointer_captured);
    assert!(ui.next_deadline().is_some());
    ui.reconcile_children(&root, vec![editor(&foreign)])?;
    assert_eq!(ui.flush(ui.now()), Err(RuntimeError::ForeignRuntime));
    assert!(!ui.interaction_state().pointer_captured);
    Ok(())
}

/// The wheel moves what is seen by what was scrolled, whatever the zoom.
#[test]
fn the_wheel_scrolls_a_zoomed_document_by_its_own_distance() -> Result {
    for scale in [1., 2.] {
        let mut ui = crate::noto_runtime();
        ui.set_viewport(Viewport::new(600., 400., 1.)?)?;
        let zoom = ZoomController::new(&ui);
        zoom.set(ViewTransform::new(ViewScale::new(scale)?, Point::ZERO))?;
        let doc = TextDocument::new(&"row\n".repeat(200))?;
        ui.mount_tree(
            ZoomView::new([(Point::ZERO, Document::view(doc).key("editor"))])
                .controller(&zoom)
                .key("zoom"),
        )?;
        frame(&mut ui);
        Driver::new(&mut ui).pointer(
            Point::new(50., 50.)?,
            PointerKind::Scroll(Point::new(0., 40.)?),
        )?;
        assert_eq!(
            prop(&ui, "scroll"),
            InspectValue::Number(40. / f64::from(scale))
        );
    }
    Ok(())
}

/// While a drag selects, the wheel and the scrolling at an edge extend it by the
/// line its press selected.
#[test]
fn a_line_selection_extends_by_lines_while_the_view_scrolls() -> Result {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(300., 140., 1.)?)?;
    let doc = TextDocument::new(&"abcdefgh\n".repeat(100))?;
    ui.mount_tree(Document::view(doc).key("editor"))?;
    frame(&mut ui);
    let selected = |ui: &Runtime| -> std::result::Result<[usize; 2], Box<dyn std::error::Error>> {
        let InspectValue::Text(range) = prop(ui, "selection") else {
            return Err("no selection".into());
        };
        let (start, end) = range.split_once("..").ok_or("a range")?;
        Ok([start.parse()?, end.parse()?])
    };
    let at = Point::new(40., 30.)?;
    let mut driver = Driver::new(&mut ui);
    driver.click_at(at)?;
    driver.click_at(at)?;
    driver.pointer(at, PointerKind::Press(PointerButton::Primary))?;
    let line = selected(&ui)?;
    assert_eq!(line[1] - line[0], 8);
    Driver::new(&mut ui).pointer(at, PointerKind::Scroll(Point::new(0., 60.)?))?;
    let wheeled = selected(&ui)?;
    assert_eq!(wheeled[0], line[0]);
    assert!(wheeled[1] > line[1]);
    assert_eq!(wheeled[1] % 9, 8);
    // Farther than the rows that were arranged reach.
    Driver::new(&mut ui).pointer(at, PointerKind::Scroll(Point::new(0., 600.)?))?;
    let far = selected(&ui)?;
    assert!(far[1] > wheeled[1] + 9 * 10);
    // What is under the pointer now, as a motion there finds it.
    Driver::new(&mut ui).pointer(at, PointerKind::Move)?;
    assert_eq!(selected(&ui)?, far);
    Driver::new(&mut ui).pointer(Point::new(40., 160.)?, PointerKind::Move)?;
    let before = selected(&ui)?;
    for _ in 0..12 {
        ui.flush(ui.now() + Duration::from_millis(17))?;
        ui.flush(ui.now())?;
    }
    let after = selected(&ui)?;
    assert_eq!(after[0], line[0]);
    assert!(after[1] > before[1]);
    assert_eq!(after[1] % 9, 8);
    Ok(())
}

/// A drag does not go on with decorations that cannot be read.
#[test]
fn a_document_with_unreadable_decorations_releases_the_pointer() -> Result {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(300., 140., 1.)?)?;
    let doc = ui.signal(TextDocument::new(&"row\n".repeat(50))?);
    let marks = crate::noto_runtime().signal(None::<DocumentDecorations>);
    let editor = || Document::edit(doc.clone());
    let root = ui.mount_tree(Row::new([editor().key("editor")]).key("row"))?;
    frame(&mut ui);
    Driver::new(&mut ui).pointer(
        Point::new(60., 40.)?,
        PointerKind::Press(PointerButton::Primary),
    )?;
    ui.pointer_input(PointerEvent::new(Point::new(60., 170.)?, PointerKind::Move))?;
    assert!(ui.next_deadline().is_some());
    let unreadable = editor().decorations(marks.read_only());
    ui.reconcile_children(&root, vec![unreadable.key("editor")])?;
    assert_eq!(ui.flush(ui.now()), Err(RuntimeError::ForeignRuntime));
    assert!(!ui.interaction_state().pointer_captured);
    ui.reconcile_children(&root, vec![editor().key("editor")])?;
    frame(&mut ui);
    assert!(ui.next_deadline().is_none());
    Ok(())
}

/// Scrolling at an edge goes on selecting after the pointer has left the window,
/// up to what the view shows when the button is released.
#[test]
fn a_selection_follows_the_scrolling_after_the_pointer_left_the_window() -> Result {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(300., 140., 1.)?)?;
    let text = TextDocument::new(&"abcdefgh\n".repeat(20))?;
    let end = text.len();
    ui.mount_tree(Document::view(text).key("editor"))?;
    frame(&mut ui);
    let outside = Point::new(290., 170.)?;
    let mut driver = Driver::new(&mut ui);
    driver.pointer(
        Point::new(40., 30.)?,
        PointerKind::Press(PointerButton::Primary),
    )?;
    driver.pointer(outside, PointerKind::Move)?;
    driver.pointer(outside, PointerKind::Leave)?;
    for _ in 0..60 {
        ui.flush(ui.now() + Duration::from_millis(17))?;
        ui.flush(ui.now())?;
    }
    let InspectValue::Text(range) = prop(&ui, "selection") else {
        return Err("no selection".into());
    };
    assert!(range.ends_with(&format!("..{end}")), "{range} of {end}");
    Ok(())
}

/// A resting pointer that selects does not keep a view busy whose lines have a
/// height that rounds.
#[test]
fn a_drag_settles_in_a_scrolled_view_with_uneven_line_heights() -> Result {
    for scale in [1., 1.1, 1.3, 1.7] {
        let mut ui = crate::noto_runtime();
        ui.set_viewport(Viewport::new(300., 140., scale)?)?;
        let text = TextDocument::new(&"abcd efgh ijkl mnop qrst\n".repeat(3000))?;
        let view = Document::view(text).style(TextStyle::Caption);
        ui.mount_tree(view.key("editor"))?;
        frame(&mut ui);
        let at = Point::new(80., 70.)?;
        let mut driver = Driver::new(&mut ui);
        for distance in [333.3, 7777.7, 21111.1] {
            driver.pointer(at, PointerKind::Scroll(Point::new(0., distance)?))?;
            driver.pointer(at, PointerKind::Press(PointerButton::Primary))?;
            driver.pointer(at, PointerKind::Scroll(Point::new(0., 77.7)?))?;
            driver.pointer(at.offset(20., 31.)?, PointerKind::Move)?;
            driver.pointer(at, PointerKind::Release(PointerButton::Primary))?;
        }
    }
    Ok(())
}
