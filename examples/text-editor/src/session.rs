//! Exercise the real application without opening a native window.
use super::{Editor, Job, application};
use pert_ui::{testing::Driver, *};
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

fn exercise(dir: &Path) -> Outcome {
    let mut host = application(dir.to_owned())?.headless()?;
    let app = host.state().clone();
    let ui = host.runtime_mut();
    let find =
        |ui: &Runtime, key: &str| -> std::result::Result<WidgetId, Box<dyn std::error::Error>> {
            Ok(ui
                .find_descendant(app.root.get().ok_or("Missing root")?, key)?
                .ok_or_else(|| format!("Missing {key}"))?)
        };
    let wrap = find(ui, "wrap")?;
    let editor = find(ui, "editor")?;
    let mut d = Driver::new(ui);
    d.type_text("First line")?;
    d.key(KeyCode::Enter)?;
    d.type_text("e\u{301}x")?;
    assert!(app.position.get()?.starts_with("Ln 2, Col 3 "));
    d.key(KeyCode::ArrowLeft)?;
    assert!(app.position.get()?.starts_with("Ln 2, Col 2 "));
    d.click(&wrap)?;
    assert!(!app.wrap.get()?);
    d.chord(KeyChord::primary('z'), KeyCode::KeyZ)?;
    assert_eq!(app.text.borrow().get()?.to_string(), "First line\n");
    d.chord(KeyChord::primary('z').shifted(), KeyCode::KeyZ)?;
    assert!(app.dirty.get()?);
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
