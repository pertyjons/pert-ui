//! Candidate editor path using the facade and optional controls.
use super::{PEAK, Relaxed, Result, live, ms, prose, reset_peak, summary};
use pert_ui::{Element, KeyAction, KeyCode, RegionLayout, Runtime, TextRenderingMode, Viewport};
use pert_ui_extras::document::{Document, TextDocument};
use std::time::{Duration, Instant};

fn key(ui: &mut Runtime, op: KeyCode) -> Result<()> {
    ui.key_input(op, KeyAction::Press)?;
    ui.key_input(op, KeyAction::Release)?;
    Ok(())
}
fn caret(ui: &Runtime) -> usize {
    let c = ui
        .inspect()
        .components
        .into_iter()
        .find(|c| c.key == "editor")
        .unwrap();
    let pert_ui::InspectValue::Text(s) = &c.details.properties["selection"] else {
        panic!()
    };
    s.split_once("..").unwrap().1.parse().unwrap()
}
fn scroll_offset(ui: &Runtime) -> f64 {
    let c = ui
        .inspect()
        .components
        .into_iter()
        .find(|c| c.key == "editor")
        .unwrap();
    let pert_ui::InspectValue::Number(offset) = c.details.properties["scroll"] else {
        panic!("missing document scroll offset")
    };
    offset
}

fn measure(
    text: &str,
    scale: f64,
    mode: TextRenderingMode,
    op: KeyCode,
    empty: usize,
) -> Result<usize> {
    let start = live();
    let mut ui = Runtime::new();
    ui.ui_settings().set_text_rendering(mode)?;
    ui.set_viewport(Viewport::new(800., 600., scale)?)?;
    let before = live();
    let value = TextDocument::new(text)?;
    let storage = live() - before;
    let doc = ui.signal(value);
    let editor = Element::new("editor", Document::edit(doc.clone()));
    let root = ui.mount_tree(Element::new("root", RegionLayout::new().center(editor)))?;
    let id = ui
        .find_descendant(&root, "editor")?
        .ok_or("missing editor")?;
    ui.flush(Duration::ZERO)?;
    ui.focus(&id)?;
    ui.flush(Duration::ZERO)?;
    ui.paint()?;
    if text.is_empty() {
        return Ok(live() - start);
    }
    if !text.contains('\n') {
        if op == KeyCode::PageDown {
            return Ok(0);
        }
        for _ in 0..90 {
            key(&mut ui, KeyCode::ArrowDown)?;
        }
        while caret(&ui) < 8192 {
            let old = caret(&ui);
            key(&mut ui, KeyCode::ArrowRight)?;
            assert!(caret(&ui) > old);
        }
        while caret(&ui) > 8192 {
            let old = caret(&ui);
            key(&mut ui, KeyCode::ArrowLeft)?;
            assert!(caret(&ui) < old);
        }
    } else {
        use pert_ui::{Point, PointerButton, PointerEvent, PointerKind};
        for (x, y) in [(798., 300.), (207., 300.)] {
            for kind in [
                PointerKind::Press(PointerButton::Primary),
                PointerKind::Release(PointerButton::Primary),
            ] {
                ui.pointer_input(PointerEvent::new(Point::new(x, y)?, kind))?;
                ui.flush(Duration::ZERO)?;
            }
        }
        assert!(
            caret(&ui) > text.len() / 4 && caret(&ui) < text.len() * 3 / 4,
            "{}",
            caret(&ui)
        );
    }
    let wheel = std::env::var_os("DOCUMENT_WHEEL").is_some();
    let initial = caret(&ui);
    let varying = std::env::var_os("VARY_SPLITS").is_some();
    let mut times = Vec::with_capacity(60);
    let mut steady = 0;
    let mut peak = 0;
    for i in 0..65 {
        let now = Duration::from_millis(i);
        if varying && op == KeyCode::Enter {
            ui.text_input("x")?;
            ui.flush(now)?;
            ui.paint()?;
        }
        if op == KeyCode::Backspace {
            ui.key_input(KeyCode::Enter, KeyAction::Press)?;
            ui.key_input(KeyCode::Enter, KeyAction::Release)?;
            if varying {
                ui.text_input("x")?;
                key(&mut ui, KeyCode::ArrowLeft)?;
            }
            ui.flush(now)?;
            ui.paint()?;
        }
        let bytes = doc.get()?.len();
        let position = caret(&ui);
        let offset = wheel.then(|| scroll_offset(&ui));
        let base = reset_peak();
        let t = Instant::now();
        if wheel {
            use pert_ui::{Point, PointerEvent, PointerKind};
            ui.pointer_input(PointerEvent::new(
                Point::new(207., 300.)?,
                PointerKind::Scroll(Point::new(0., 600.)?),
            ))?;
        } else if op == KeyCode::KeyX {
            ui.text_input("x")?
        } else {
            ui.key_input(op, KeyAction::Press)?;
            ui.key_input(op, KeyAction::Release)?;
        }
        ui.flush(now)?;
        ui.paint()?;
        let elapsed = ms(t.elapsed());
        if i >= 5 {
            times.push(elapsed);
            peak = peak.max(PEAK.load(Relaxed) - base);
        }
        if i == 4 {
            steady = live() - start
        }
        let expected = match op {
            KeyCode::Backspace => bytes - 1,
            KeyCode::PageDown => bytes,
            _ => bytes + 1,
        };
        assert_eq!(doc.get()?.len(), expected);
        if let Some(old) = offset {
            assert!(scroll_offset(&ui) > old);
            assert_eq!(caret(&ui), position);
        } else if op == KeyCode::PageDown {
            assert!(caret(&ui) > position);
        }
        if op == KeyCode::Enter {
            assert_eq!(doc.get()?.slice(position..position + 1)?, "\n");
            key(&mut ui, KeyCode::Backspace)?;
            ui.flush(now)?;
            ui.paint()?;
            assert_eq!(caret(&ui), position);
        }
    }
    let action = if wheel {
        "Wheel".to_owned()
    } else {
        format!("{op:?}")
    };
    println!(
        "{action} at {initial} {} ms, storage {storage}, empty {empty}, warm delta {}, extra peak {peak}",
        summary(&times),
        steady.saturating_sub(empty)
    );
    Ok(steady)
}
pub(super) fn run() -> Result<()> {
    if std::env::var_os("DOCUMENT_MEMORY").is_some() {
        for scale in [1., 2.] {
            memory(&prose(1 << 20), scale)?;
        }
        return Ok(());
    }
    if std::env::var_os("DOCUMENT_ACTIONS").is_some() {
        let invalid = "a".repeat(65536);
        let mut samples = Vec::with_capacity(60);
        for i in 0..65 {
            let start = Instant::now();
            assert!(matches!(
                TextDocument::new(&invalid),
                Err(pert_ui_extras::document::TextDocumentError::ParagraphTooLong)
            ));
            if i >= 5 {
                samples.push(ms(start.elapsed()));
            }
        }
        println!("64 KiB line refused {} ms", summary(&samples));
        for (name, text) in [
            ("prose", prose(1 << 20)),
            (
                "log",
                (0..50000)
                    .map(|i| format!("{i:05} {}\n", "event ".repeat(19)))
                    .collect(),
            ),
            (
                "mixed",
                "hello e\u{301} שלום\t👩‍💻 123 مرحبا end\n".repeat(20000),
            ),
        ] {
            for scale in [1., 2.] {
                println!("{name} {} bytes, scale {scale} PhaseLine", text.len());
                if name == "mixed" {
                    let mode = TextRenderingMode::PhaseLine;
                    let empty = measure("", scale, mode, KeyCode::KeyX, 0)?;
                    for op in [
                        KeyCode::KeyX,
                        KeyCode::Enter,
                        KeyCode::Backspace,
                        KeyCode::PageDown,
                    ] {
                        measure(&text, scale, mode, op, empty)?;
                    }
                }
                actions(&text, scale)?;
            }
        }
        return Ok(());
    }
    for (name, text) in [
        ("prose", prose(1 << 20)),
        (
            "log",
            (0..50000)
                .map(|i| format!("{i:05} {}\n", "event ".repeat(19)))
                .collect(),
        ),
        ("short", "event with short label!\n".repeat(50000)),
        ("long", "a".repeat(16384 - 65)),
    ] {
        if std::env::var_os("DOCUMENT_WHEEL").is_some() && name == "long" {
            continue;
        }
        for mode in [TextRenderingMode::PhaseLine, TextRenderingMode::LineMask] {
            if std::env::var_os("VARY_SPLITS").is_some() && mode == TextRenderingMode::LineMask {
                continue;
            }
            for scale in [1., 2.] {
                println!("{name} {} bytes, scale {scale} {mode:?}", text.len());
                let empty = measure("", scale, mode, KeyCode::KeyX, 0)?;
                for op in [
                    KeyCode::KeyX,
                    KeyCode::Enter,
                    KeyCode::Backspace,
                    KeyCode::PageDown,
                ] {
                    if std::env::var_os("VARY_SPLITS").is_some()
                        && !matches!(op, KeyCode::Enter | KeyCode::Backspace)
                    {
                        continue;
                    }
                    if std::env::var_os("DOCUMENT_WHEEL").is_some() && op != KeyCode::PageDown {
                        continue;
                    }
                    measure(&text, scale, mode, op, empty)?;
                }
            }
        }
    }
    Ok(())
}

struct Clipboard(String);
impl pert_ui::Clipboard for Clipboard {
    fn read_text(&mut self) -> std::result::Result<String, pert_ui::ClipboardError> {
        Ok(self.0.clone())
    }
    fn write_text(&mut self, text: &str) -> std::result::Result<(), pert_ui::ClipboardError> {
        self.0 = text.to_owned();
        Ok(())
    }
}

fn memory(text: &str, scale: f64) -> Result<()> {
    use pert_ui::{TextCommand, TextCommandOutcome, testing::HostIntegration};
    let mode = TextRenderingMode::PhaseLine;
    let empty = measure("", scale, mode, KeyCode::KeyX, 0)?;
    let start = live();
    let mut ui = Runtime::new();
    ui.ui_settings().set_text_rendering(mode)?;
    ui.set_viewport(Viewport::new(800., 600., scale)?)?;
    let doc = ui.signal(TextDocument::new(text)?);
    let editor = Element::new("editor", Document::edit(doc.clone()));
    let root = ui.mount_tree(Element::new("root", RegionLayout::new().center(editor)))?;
    let id = ui
        .find_descendant(&root, "editor")?
        .ok_or("missing editor")?;
    ui.flush(Duration::ZERO)?;
    ui.focus(&id)?;
    ui.flush(Duration::ZERO)?;
    ui.paint()?;
    for _ in 0..100 {
        ui.text_input("x")?;
        ui.flush(Duration::ZERO)?;
        ui.paint()?;
    }
    assert_eq!(doc.get()?.len(), text.len() + 100);
    let steady = live() - start - empty;
    let base = reset_peak();
    ui.text_input("z")?;
    ui.flush(Duration::ZERO)?;
    ui.paint()?;
    let insert = PEAK.load(Relaxed) - base;
    let k = 100 * 1024;
    ui.set_clipboard(Clipboard(prose(k)))?;
    let base = reset_peak();
    assert_eq!(
        ui.text_command(&id, TextCommand::Paste)?,
        TextCommandOutcome::Handled
    );
    ui.flush(Duration::ZERO)?;
    ui.paint()?;
    let paste = PEAK.load(Relaxed) - base;
    let size = doc.get()?.len();
    assert_eq!(size, text.len() + 101 + k);
    let base = reset_peak();
    assert_eq!(
        ui.text_command(&id, TextCommand::SelectAll)?,
        TextCommandOutcome::Handled
    );
    assert_eq!(
        ui.text_command(&id, TextCommand::Copy)?,
        TextCommandOutcome::Handled
    );
    ui.flush(Duration::ZERO)?;
    ui.paint()?;
    let copy = PEAK.load(Relaxed) - base;
    assert_eq!(ui.clipboard_text()?, doc.get()?.to_string());
    println!(
        "scale {scale} PhaseLine, input {}, empty {empty}, warm delta after 100 inserts {steady}, extra peaks: insert {insert}, paste {paste} (read clone {k}), select-all and copy {copy} (write clone {size})",
        text.len()
    );
    Ok(())
}

fn modified(ui: &mut Runtime, modifier: KeyCode, code: KeyCode) -> Result<()> {
    ui.key_input(modifier, KeyAction::Press)?;
    key(ui, code)?;
    ui.key_input(modifier, KeyAction::Release)?;
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Paste,
    CopyAll,
    Down,
    End,
    External,
    Compose,
}

fn actions(text: &str, scale: f64) -> Result<()> {
    use Action::*;
    use pert_ui::{TextCommand, TextCommandOutcome, TextPreedit, testing::HostIntegration};
    // A one-character line gives every corpus the same guaranteed LF crossing.
    let original = TextDocument::new(&format!("a\n{text}"))?;
    let alternate = TextDocument::new(&format!("b\n{text}"))?;
    let pre = TextPreedit::new("かな", Some(6..6))?;
    let k = 100 * 1024;
    for action in [Paste, CopyAll, Down, End, External, Compose] {
        let mut ui = Runtime::new();
        ui.ui_settings()
            .set_text_rendering(TextRenderingMode::PhaseLine)?;
        ui.set_viewport(Viewport::new(800., 600., scale)?)?;
        ui.set_clipboard(Clipboard(prose(k)))?;
        let doc = ui.signal(original.clone());
        let id = ui.mount_tree(Element::new("editor", Document::edit(doc.clone())))?;
        let frame = |ui: &mut Runtime| -> Result<()> {
            ui.flush(Duration::ZERO)?;
            ui.paint()?;
            Ok(())
        };
        frame(&mut ui)?;
        ui.focus(&id)?;
        frame(&mut ui)?;
        let mut times = Vec::with_capacity(60);
        let mut peak = 0;
        for i in 0..65 {
            if doc.get()?.revision() != original.revision() {
                doc.set(original.clone())?;
                frame(&mut ui)?;
            }
            modified(&mut ui, KeyCode::primary(), KeyCode::Home)?;
            if action == Compose {
                key(&mut ui, KeyCode::End)?;
                modified(&mut ui, KeyCode::ShiftLeft, KeyCode::ArrowRight)?;
                assert_eq!(caret(&ui), 2);
            }
            frame(&mut ui)?;
            let base = reset_peak();
            let start = Instant::now();
            match action {
                Paste => assert_eq!(
                    ui.text_command(&id, TextCommand::Paste)?,
                    TextCommandOutcome::Handled
                ),
                CopyAll => {
                    assert_eq!(
                        ui.text_command(&id, TextCommand::SelectAll)?,
                        TextCommandOutcome::Handled
                    );
                    assert_eq!(
                        ui.text_command(&id, TextCommand::Copy)?,
                        TextCommandOutcome::Handled
                    );
                }
                Down => key(&mut ui, KeyCode::ArrowDown)?,
                End => modified(&mut ui, KeyCode::primary(), KeyCode::End)?,
                External => {
                    doc.set(alternate.clone())?;
                }
                Compose => {
                    ui.text_preedit(&pre)?;
                    frame(&mut ui)?;
                    assert_eq!(doc.get()?.revision(), original.revision());
                    ui.text_input("仮名")?;
                }
            }
            frame(&mut ui)?;
            let elapsed = ms(start.elapsed());
            if i >= 5 {
                times.push(elapsed);
                peak = peak.max(PEAK.load(Relaxed) - base);
            }
            match action {
                Paste => assert_eq!(doc.get()?.len(), original.len() + k),
                CopyAll => assert_eq!(ui.clipboard_text()?.len(), original.len()),
                Down => assert!(caret(&ui) >= 2),
                End => assert_eq!(caret(&ui), original.len()),
                External => assert_eq!(doc.get()?.revision(), alternate.revision()),
                Compose => assert_eq!(doc.get()?.slice(0..7)?, "a仮名"),
            }
        }
        println!("{action:?} {} ms, extra peak {peak}", summary(&times));
    }
    Ok(())
}
