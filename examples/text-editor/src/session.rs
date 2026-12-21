//! Exercise the real application without opening a native window.
use super::{Editor, Job, application};
use pert_ui::{
    testing::{Driver, HostIntegration},
    *,
};
use std::{fs, path::Path, time::Duration};

type Outcome = std::result::Result<(), Box<dyn std::error::Error>>;

pub(super) fn run() -> Outcome {
    let dir = std::env::temp_dir().join(format!("pert-ui-text-editor-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let result = exercise(&dir);
    fs::remove_dir_all(&dir)?;
    result
}

fn wait(ui: &mut Runtime, app: &Editor) -> Outcome {
    Driver::new(ui).wait_until(Duration::from_secs(10), |_| Ok(!app.busy.get()?))?;
    assert!(
        !app.message.get()?.starts_with("File error"),
        "{}",
        app.message.get()?
    );
    Ok(())
}

#[derive(Default)]
struct MemoryClipboard(String);
impl Clipboard for MemoryClipboard {
    fn read_text(&mut self) -> std::result::Result<String, ClipboardError> {
        Ok(self.0.clone())
    }
    fn write_text(&mut self, text: &str) -> std::result::Result<(), ClipboardError> {
        self.0 = text.to_owned();
        Ok(())
    }
}

/// Finds text and goes to lines far outside the viewport.
fn navigate(ui: &mut Runtime, app: &Editor, editor: &WidgetId) -> Outcome {
    let before = app.text.borrow().get()?;
    ui.focus(editor)?;
    ui.text_command(editor, TextCommand::SelectAll)?;
    ui.set_clipboard_text(&format!("needle\n{}needle", "hay\n".repeat(500)))?;
    ui.text_command(editor, TextCommand::Paste)?;
    let mut d = Driver::new(ui);
    d.chord(KeyChord::primary('f'), KeyCode::KeyF)?;
    d.type_text("needle")?;
    let field = ui.focused().ok_or("Find has no focus")?;
    // The caret is at the end, so the first match is found from the top.
    for place in ["Ln 1, Col 7 ", "Ln 502, Col 7 ", "Ln 1, Col 7 "] {
        Driver::new(ui).key(KeyCode::Enter)?;
        assert!(
            app.position.get()?.starts_with(place),
            "{}",
            app.position.get()?
        );
        assert_eq!(ui.focused().as_ref(), Some(&field));
    }
    // Whole words skip the matches inside "needle".
    let find = |ui: &Runtime, key: &str| -> std::result::Result<_, Box<dyn std::error::Error>> {
        Ok(ui
            .find_descendant(app.root.get().ok_or("Missing root")?, key)?
            .ok_or_else(|| format!("Missing {key}"))?)
    };
    let (next, whole_words) = (find(ui, "next")?, find(ui, "whole-words")?);
    app.query.set("need".into())?;
    Driver::new(ui).click(&next)?;
    assert!(app.position.get()?.starts_with("Ln 502, Col 5 "));
    Driver::new(ui).click(&whole_words)?;
    assert!(app.whole_words.get()?);
    Driver::new(ui).click(&next)?;
    assert_eq!(app.message.get()?, "No match for “need”");
    app.query.set("needle".into())?;
    Driver::new(ui).click(&next)?;
    assert!(app.position.get()?.starts_with("Ln 1, Col 7 "));
    app.query.set("NEEDLE".into())?;
    Driver::new(ui).click(&next)?;
    assert_eq!(app.message.get()?, "No match for “NEEDLE”");
    let case = find(ui, "match-case")?;
    Driver::new(ui).click(&case)?;
    Driver::new(ui).click(&next)?;
    assert!(app.position.get()?.starts_with("Ln 502, Col 7 "));
    assert_eq!(super::find_match("åK!", "k", false), Some((2, 3)));
    ui.focus(&field)?;
    // Edit > Cut reaches the focused search field, not the match.
    let document = app.text.borrow().get()?.revision();
    ui.text_command(&field, TextCommand::SelectAll)?;
    let edit_menu = ui
        .find_descendant(app.root.get().ok_or("Missing root")?, "title/edit")?
        .ok_or("Missing Edit menu")?;
    let mut d = Driver::new(ui);
    d.click(&edit_menu)?;
    d.key(KeyCode::Home)?;
    d.key(KeyCode::Enter)?;
    assert_eq!(app.text.borrow().get()?.revision(), document);
    assert!(app.query.get()?.is_empty());
    let mut d = Driver::new(ui);
    d.chord(KeyChord::primary('g'), KeyCode::KeyG)?;
    d.type_text("503")?;
    d.key(KeyCode::Enter)?;
    assert_eq!(app.message.get()?, "Enter a line from 1 to 502");
    d.chord(KeyChord::primary('g'), KeyCode::KeyG)?;
    d.type_text("400")?;
    d.key(KeyCode::Enter)?;
    assert!(app.position.get()?.starts_with("Ln 400, Col 1 "));
    assert_eq!(ui.focused().as_ref(), Some(editor));
    // Navigation is not part of the history.
    Driver::new(ui).chord(KeyChord::primary('z'), KeyCode::KeyZ)?;
    assert_eq!(app.text.borrow().get()?.revision(), before.revision());
    Ok(())
}

fn noto_fonts() -> pert_ui::FontSource {
    pert_ui::FontSource::fixed(
        pert_ui::FontData::from_static(pert_ui_noto::SANS),
        pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO),
    )
    .expect("bundled Noto fonts are valid")
}

fn exercise(dir: &Path) -> Outcome {
    let mut host = application(dir.to_owned())?
        .fonts(noto_fonts())
        .headless()?;
    let app = host.state().clone();
    let ui = host.runtime_mut();
    ui.set_clipboard(MemoryClipboard::default())?;
    let find =
        |ui: &Runtime, key: &str| -> std::result::Result<WidgetId, Box<dyn std::error::Error>> {
            Ok(ui
                .find_descendant(app.root.get().ok_or("Missing root")?, key)?
                .ok_or_else(|| format!("Missing {key}"))?)
        };
    let view_menu = find(ui, "title/view")?;
    let edit_menu = find(ui, "title/edit")?;
    let editor = find(ui, "editor")?;
    let mut d = Driver::new(ui);
    d.type_text("First line Fi")?;
    d.key(KeyCode::Enter)?;
    assert_eq!(app.text.borrow().get()?.to_string(), "First line First");
    assert_eq!(d.runtime().focused(), Some(editor.clone()));
    d.chord(KeyChord::primary('z'), KeyCode::KeyZ)?;
    assert_eq!(app.text.borrow().get()?.to_string(), "First line Fi");
    for _ in 0..3 {
        d.key(KeyCode::Backspace)?;
    }
    d.key(KeyCode::Enter)?;
    d.type_text("e\u{301}x")?;
    assert!(app.position.get()?.starts_with("Ln 2, Col 3 "));
    d.key(KeyCode::ArrowLeft)?;
    assert!(app.position.get()?.starts_with("Ln 2, Col 2 "));
    // View -> Word wrap toggles wrap while keeping focus and undo history.
    d.click(&view_menu)?;
    d.key(KeyCode::Enter)?;
    assert!(!app.wrap.get()?);
    // View -> Font -> Proportional switches document typography in place.
    d.click(&view_menu)?;
    d.key(KeyCode::ArrowDown)?;
    d.key(KeyCode::ArrowDown)?;
    d.key(KeyCode::ArrowRight)?;
    d.key(KeyCode::ArrowDown)?;
    d.key(KeyCode::Enter)?;
    assert_eq!(app.font.get()?, TextStyle::Body);
    // View -> Theme -> Light switches the active theme mode.
    d.click(&view_menu)?;
    d.key(KeyCode::ArrowDown)?;
    d.key(KeyCode::ArrowDown)?;
    d.key(KeyCode::ArrowDown)?;
    d.key(KeyCode::ArrowRight)?;
    d.key(KeyCode::ArrowDown)?;
    d.key(KeyCode::Enter)?;
    assert_eq!(ui.theme().mode()?, ThemeMode::Light);
    assert_eq!(ui.focused().as_ref(), Some(&editor));
    // Undo must still reach the editor after all three View actions.
    let mut d = Driver::new(ui);
    d.chord(KeyChord::primary('z'), KeyCode::KeyZ)?;
    assert_eq!(app.text.borrow().get()?.to_string(), "First line\n");
    d.chord(KeyChord::primary('z').shifted(), KeyCode::KeyZ)?;
    let original = "First line\ne\u{301}x";
    assert_eq!(app.text.borrow().get()?.to_string(), original);

    // Check the actual selection and clipboard, independently of undo.
    d.click(&edit_menu)?;
    d.key(KeyCode::End)?;
    // Select all sits above Find and Go to line.
    d.key(KeyCode::ArrowUp)?;
    d.key(KeyCode::ArrowUp)?;
    d.key(KeyCode::Enter)?;
    d.click(&edit_menu)?;
    d.key(KeyCode::Home)?;
    d.key(KeyCode::ArrowDown)?;
    d.key(KeyCode::Enter)?;
    assert_eq!(ui.clipboard_text()?, original);
    assert_eq!(app.text.borrow().get()?.to_string(), original);
    ui.set_clipboard_text("old clipboard")?;
    let mut d = Driver::new(ui);
    d.click(&edit_menu)?;
    d.key(KeyCode::Home)?;
    d.key(KeyCode::Enter)?;
    assert!(app.text.borrow().get()?.is_empty());
    assert_eq!(ui.clipboard_text()?, original);
    // With no selection or text, Paste is the first available action.
    ui.set_clipboard_text(&"x".repeat(super::TextDocument::MAX_PARAGRAPH_BYTES + 1))?;
    let mut d = Driver::new(ui);
    d.click(&edit_menu)?;
    d.key(KeyCode::Home)?;
    d.key(KeyCode::Enter)?;
    assert_eq!(app.message.get()?, "Paste unavailable");
    assert!(app.text.borrow().get()?.is_empty());
    ui.set_clipboard_text(original)?;
    let mut d = Driver::new(ui);
    d.click(&edit_menu)?;
    d.key(KeyCode::Home)?;
    d.key(KeyCode::Enter)?;
    assert_eq!(app.text.borrow().get()?.to_string(), original);
    assert!(app.dirty.get()?);
    assert!(app.message.get()?.is_empty());
    // F10 -> File -> Save as. A rejected suggested name fails after
    // the menu callback returns, before any file operation starts.
    app.path.set(Some(dir.join("bad\nname")))?;
    d.key(KeyCode::F10)?;
    d.key(KeyCode::Enter)?;
    d.key(KeyCode::End)?;
    d.key(KeyCode::Enter)?;
    assert!(
        app.message.get()?.starts_with("Command failed"),
        "{:?}",
        app.message.get()?
    );
    app.path.set(None)?;
    d.chord(KeyChord::primary('s'), KeyCode::KeyS)?;
    assert_eq!(app.picker.status().get()?, FileDialogStatus::Open);
    d.wait_until(Duration::from_secs(10), |_| app.picker.accept())?;
    d.settle()?;
    wait(ui, &app)?;
    let path = dir.join("Untitled.txt");
    assert_eq!(fs::read_to_string(&path)?, "First line\ne\u{301}x");
    assert!(!app.dirty.get()?);
    ui.focus(&editor)?;
    let mut d = Driver::new(ui);
    d.type_text("!")?;
    d.chord(KeyChord::primary('s'), KeyCode::KeyS)?;
    wait(ui, &app)?;
    assert_eq!(
        fs::read_to_string(&path)?,
        app.text.borrow().get()?.to_string()
    );
    let mut d = Driver::new(ui);
    d.chord(KeyChord::primary('n'), KeyCode::KeyN)?;
    assert!(app.text.borrow().get()?.is_empty());
    d.type_text("Keep this")?;
    d.chord(KeyChord::primary('n'), KeyCode::KeyN)?;
    assert_eq!(app.confirm.status().get()?, DialogStatus::Open);
    d.key(KeyCode::Escape)?;
    assert_eq!(app.text.borrow().get()?.to_string(), "Keep this");
    fs::write(&path, "first\r\nsecond")?;
    d.chord(KeyChord::primary('o'), KeyCode::KeyO)?;
    assert_eq!(app.picker.status().get()?, FileDialogStatus::Open);
    let entries = find(ui, "entries")?;
    Driver::new(ui).wait_until(Duration::from_secs(10), |ui| {
        Ok(!ui.children(&entries)?.is_empty())
    })?;
    let row = ui.children(&entries)?[0].clone();
    Driver::new(ui).click(&row)?;
    assert!(app.picker.accept()?);
    Driver::new(ui).settle()?;
    wait(ui, &app)?;
    assert_eq!(app.confirm.status().get()?, DialogStatus::Open);
    let discard = find(ui, "discard")?;
    Driver::new(ui).click(&discard)?;
    assert_eq!(app.text.borrow().get()?.to_string(), "first\nsecond");
    assert_eq!(find(ui, "editor")?, editor);
    assert!(!app.dirty.get()?);
    ui.focus(&editor)?;
    Driver::new(ui).type_text("edited ")?;
    let edited = app.text.borrow().get()?;
    let invalid = dir.join("invalid.txt");
    fs::write(&invalid, [0xff])?;
    app.start(Job::Open(invalid))?;
    Driver::new(ui).wait_until(Duration::from_secs(10), |_| Ok(!app.busy.get()?))?;
    assert!(app.message.get()?.starts_with("File error"));
    assert_eq!(app.text.borrow().get()?.revision(), edited.revision());
    assert!(app.dirty.get()?);
    ui.paint()?;
    assert!(
        ui.validation_report().issues.is_empty(),
        "{:?}",
        ui.validation_report().issues
    );
    let window = host.main_window();
    navigate(host.runtime_mut(), &app, &editor)?;
    let NativeCloseAction::Defer(decision) = host.admit_close(&window)? else {
        return Err("Expected close confirmation".into());
    };
    Driver::new(host.runtime_mut()).settle()?;
    Driver::new(host.runtime_mut()).key(KeyCode::Escape)?;
    assert_eq!(decision.get()?, Some(WindowCloseAction::KeepOpen));
    host.shutdown()?;
    println!("Text editor session passed");
    Ok(())
}
