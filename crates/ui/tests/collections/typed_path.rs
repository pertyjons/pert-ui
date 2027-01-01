//! Going to a folder or a file by typing its path in a file browser.
use crate::support::{self, press, settle, widget};
use pert_ui::*;
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn dir(path: &str) -> DirectoryEntry {
    DirectoryEntry::new(path, EntryKind::Directory)
}
fn file(path: &str) -> DirectoryEntry {
    DirectoryEntry::new(path, EntryKind::File)
}

/// `path` with the platform's separators, as the browser writes a path.
fn native(path: &str) -> String {
    path.replace('/', std::path::MAIN_SEPARATOR_STR)
}

struct Stage {
    ui: Runtime,
    files: FileBrowserController,
    requests: Rc<RefCell<Vec<DirectoryRequest>>>,
    browser: WidgetId,
}
impl Stage {
    /// A browser of `/r`, which is listed, with its entry list focused.
    fn new() -> Self {
        Self::offering(|_| true.into())
    }
    fn offering(actions: impl FnOnce(&Runtime) -> Permission) -> Self {
        let mut stage = Self::rooted("/r", actions);
        stage.answer(
            "/r",
            Ok(vec![
                dir("/r/.cache").with_hidden(true),
                dir("/r/docs"),
                dir("/r/Downloads"),
                dir("/r/src"),
                file("/r/a.txt"),
                file("/r/.env").with_hidden(true),
            ]),
        );
        stage
    }
    /// A browser of `root`, whose listing is not answered yet.
    fn rooted(root: &str, actions: impl FnOnce(&Runtime) -> Permission) -> Self {
        let mut ui = support::noto_runtime();
        ui.set_viewport(Viewport::new(800.0, 600.0, 1.0).unwrap())
            .unwrap();
        let requests = Rc::new(RefCell::new(Vec::new()));
        let queue = requests.clone();
        let selection = ListSelection::new(&ui, SelectionMode::Single);
        let files = FileBrowserController::new(&ui, selection, [root], move |request| {
            queue.borrow_mut().push(request);
        })
        .unwrap();
        let browser = FileBrowser::new(&files, 24.0)
            .unwrap()
            .actions(actions(&ui));
        let browser = Element::new("browser", browser).with_grow(1);
        let root = Column::new([browser]);
        let browser = ui.mount_tree(Element::new("root", root)).unwrap();
        settle(&mut ui);
        let mut stage = Self {
            ui,
            files,
            requests,
            browser,
        };
        let entries = widget(&stage.ui, &stage.browser, "entries");
        stage.ui.focus(&entries).unwrap();
        stage
    }
    /// Opens the field with its key.
    fn open(&mut self) {
        let held = KeyCode::primary();
        self.ui.key_input(held, KeyAction::Press).unwrap();
        press(&mut self.ui, KeyCode::KeyL);
        self.ui.key_input(held, KeyAction::Release).unwrap();
        settle(&mut self.ui);
    }
    /// Opens the field and types `text` over what it holds.
    fn types(&mut self, text: &str) {
        self.open();
        self.ui.text_input(text).unwrap();
        settle(&mut self.ui);
    }
    fn goes(&mut self, text: &str) {
        self.types(text);
        press(&mut self.ui, KeyCode::Enter);
        settle(&mut self.ui);
    }
    #[track_caller]
    fn answer(
        &mut self,
        folder: &str,
        listing: Result<Vec<DirectoryEntry>, ListingError>,
    ) -> ListingDelivery {
        let request = {
            let mut requests = self.requests.borrow_mut();
            let at = requests
                .iter()
                .rposition(|request| request.directory() == Path::new(folder));
            requests.remove(at.unwrap_or_else(|| panic!("no request for {folder}")))
        };
        let delivery = self.files.deliver(request.respond(listing)).unwrap();
        settle(&mut self.ui);
        delivery
    }
    fn asked(&self) -> Vec<PathBuf> {
        let requests = self.requests.borrow();
        requests
            .iter()
            .map(|request| request.directory().to_owned())
            .collect()
    }
    /// The rows under the field, the highlighted one marked with `*`.
    fn rows(&self) -> Vec<String> {
        let components = self.ui.inspect().components;
        let shown = components.iter().filter(|component| component.visible);
        shown
            .filter_map(|row| {
                let InspectValue::Bool(highlighted) = row.details.properties.get("highlighted")?
                else {
                    return None;
                };
                let name = row.details.semantics.as_ref()?.name.clone()?;
                Some(if *highlighted {
                    format!("*{name}")
                } else {
                    name
                })
            })
            .collect()
    }
    fn field(&self) -> Option<String> {
        let components = self.ui.inspect().components;
        let field = components
            .iter()
            .find(|component| component.visible && component.key == "search")?;
        match field.details.properties.get("query") {
            Some(InspectValue::Text(text)) => Some(text.clone()),
            other => panic!("no query: {other:?}"),
        }
    }
    fn says(&self, text: &str) -> bool {
        self.ui.inspect().components.iter().any(|shown| {
            let named = shown.details.semantics.as_ref();
            shown.visible && named.is_some_and(|named| named.name.as_deref() == Some(text))
        })
    }
    fn current(&self) -> PathBuf {
        self.files.current().get().unwrap()
    }
    fn selected(&self) -> Vec<PathBuf> {
        self.files.selected_paths().unwrap()
    }
}

fn error(kind: ListingErrorKind, message: &str) -> Result<Vec<DirectoryEntry>, ListingError> {
    Err(ListingError::new(kind, message))
}

#[test]
fn the_field_starts_with_the_current_folder_and_escape_closes_it() {
    let mut stage = Stage::new();
    let focused = stage.ui.focused();
    stage.open();
    assert_eq!(
        stage.field(),
        Some(format!("/r{}", std::path::MAIN_SEPARATOR))
    );
    // The folder itself, and the ones it holds; hidden ones are shown here.
    assert_eq!(
        stage.rows(),
        [&*native("*/r"), ".cache", "docs", "Downloads", "src"]
    );
    // The same key again leaves what is typed.
    stage.ui.text_input("x").unwrap();
    assert_eq!(stage.field().as_deref(), Some("x"), "the text was selected");
    stage.open();
    assert_eq!(stage.field().as_deref(), Some("x"));
    press(&mut stage.ui, KeyCode::Escape);
    settle(&mut stage.ui);
    assert_eq!(stage.field(), None);
    assert_eq!(stage.ui.focused(), focused);
    assert_eq!(stage.current(), Path::new("/r"));
    assert!(stage.asked().is_empty());
    // The button opens it too.
    let button = widget(&stage.ui, &stage.browser, "type-path");
    testing::Driver::new(&mut stage.ui).click(&button).unwrap();
    settle(&mut stage.ui);
    assert_eq!(
        stage.field(),
        Some(format!("/r{}", std::path::MAIN_SEPARATOR))
    );
    press(&mut stage.ui, KeyCode::Escape);
    // The text is selected again the next time, wherever the caret was left.
    for _ in 0..2 {
        stage.types("/etc");
        assert_eq!(stage.field().as_deref(), Some("/etc"));
        press(&mut stage.ui, KeyCode::Escape);
        stage.open();
        press(&mut stage.ui, KeyCode::ArrowRight);
        press(&mut stage.ui, KeyCode::Escape);
        settle(&mut stage.ui);
    }
}

#[test]
fn folders_that_continue_the_text_are_suggested() {
    let mut stage = Stage::new();
    stage.files.set_show_hidden(false).unwrap();
    stage.types("d");
    assert_eq!(stage.rows(), [&*native("*/r/d"), "docs", "Downloads"]);
    // A hidden folder is suggested once its dot is typed, or when they show.
    stage.types("");
    press(&mut stage.ui, KeyCode::Backspace);
    settle(&mut stage.ui);
    assert_eq!(stage.rows(), ["*docs", "Downloads", "src"]);
    stage.ui.text_input(".").unwrap();
    settle(&mut stage.ui);
    assert_eq!(stage.rows(), [&*native("*/r"), ".cache"]);
    // Down and Enter go to a suggestion.
    press(&mut stage.ui, KeyCode::ArrowDown);
    settle(&mut stage.ui);
    assert_eq!(stage.rows(), [&*native("/r"), "*.cache"]);
    press(&mut stage.ui, KeyCode::Enter);
    settle(&mut stage.ui);
    assert_eq!(stage.field(), None);
    assert_eq!(stage.current(), Path::new("/r"), "not before the answer");
    stage.answer("/r/.cache", Ok(Vec::new()));
    assert_eq!(stage.current(), Path::new("/r/.cache"));
}

#[test]
fn a_folder_that_is_not_listed_is_asked_for_once() {
    let mut stage = Stage::new();
    stage.types("src/");
    assert_eq!(stage.asked(), [PathBuf::from("/r/src")]);
    assert_eq!(stage.rows(), [native("*/r/src")]);
    stage.ui.text_input("d").unwrap();
    settle(&mut stage.ui);
    assert_eq!(stage.asked().len(), 1);
    press(&mut stage.ui, KeyCode::ArrowDown);
    // The answer keeps the text, and the browser where it is.
    let listing = vec![dir("/r/src/data"), dir("/r/src/Deep"), file("/r/src/d.rs")];
    stage.answer("/r/src", Ok(listing));
    assert_eq!(stage.rows(), [&*native("*/r/src/d"), "data", "Deep"]);
    assert_eq!(stage.field().as_deref(), Some("src/d"));
    assert_eq!(stage.current(), Path::new("/r"));
    // A folder that cannot be listed suggests nothing and is not asked again.
    stage.ui.text_input("x/").unwrap();
    settle(&mut stage.ui);
    stage.answer("/r/src/dx", error(ListingErrorKind::NotFound, "gone"));
    stage.ui.text_input("y").unwrap();
    settle(&mut stage.ui);
    assert!(stage.asked().is_empty());
    assert_eq!(stage.rows(), [native("*/r/src/dx/y")]);
    // One that is no longer typed is not waited for.
    stage.ui.text_input("/").unwrap();
    settle(&mut stage.ui);
    press(&mut stage.ui, KeyCode::Escape);
    settle(&mut stage.ui);
    let late = stage.answer("/r/src/dx/y", Ok(Vec::new()));
    assert_eq!(late, ListingDelivery::Stale);
}

#[test]
fn a_typed_folder_opens_when_it_is_listed() -> TestResult {
    let mut stage = Stage::new();
    stage.files.set_home("/home/ada")?;
    for (text, folder) in [
        ("/etc", "/etc"),
        ("../r/src/", "/r/src"),
        ("~", "/home/ada"),
        ("./notes", "/home/ada/notes"),
    ] {
        stage.goes(text);
        assert_eq!(stage.field(), None, "{text}");
        assert_ne!(stage.current(), Path::new(folder));
        stage.answer(folder, Ok(vec![file(&format!("{folder}/x"))]));
        assert_eq!(stage.current(), Path::new(folder));
        assert_eq!(stage.files.shown_entries().get()?.len(), 1);
    }
    assert!(matches!(
        stage.files.set_home(""),
        Err(FileBrowserError::InvalidHome(_))
    ));
    Ok(())
}

#[test]
fn a_typed_file_is_made_active_in_its_folder() -> TestResult {
    let mut stage = Stage::new();
    stage.files.set_show_hidden(false)?;
    let listing = || {
        Ok(vec![
            file("/r/src/main.rs"),
            file("/r/src/.env").with_hidden(true),
            file("/r/src/b.bin"),
            DirectoryEntry::unreadable(
                "/r/src/bad",
                ListingError::new(ListingErrorKind::Other, "cannot be read"),
            ),
        ])
    };
    let not_a_folder = || error(ListingErrorKind::NotADirectory, "not a directory");
    stage.goes("src/main.rs");
    stage.answer("/r/src/main.rs", not_a_folder());
    assert_eq!(stage.current(), Path::new("/r"));
    stage.answer("/r/src", listing());
    assert_eq!(stage.current(), Path::new("/r/src"));
    assert_eq!(stage.selected(), [PathBuf::from("/r/src/main.rs")]);
    // A hidden file turns hidden files on.
    stage.goes(".env");
    stage.answer("/r/src/.env", not_a_folder());
    stage.answer("/r/src", listing());
    assert_eq!(stage.selected(), [PathBuf::from("/r/src/.env")]);
    assert!(stage.files.show_hidden().get()?);
    // Nor is another file gone to when the typed one is missing, or one that
    // cannot be read.
    for (name, message) in [
        ("main2.rs", "No such file or folder"),
        ("bad", "cannot be read"),
    ] {
        stage.goes(&format!("/r/src/{name}"));
        stage.answer(&format!("/r/src/{name}"), not_a_folder());
        stage.answer("/r/src", listing());
        assert!(stage.says(message), "{message}");
        press(&mut stage.ui, KeyCode::Escape);
        settle(&mut stage.ui);
        assert_eq!(stage.selected(), [PathBuf::from("/r/src/.env")]);
    }
    // A file the list leaves out is not gone to.
    stage
        .files
        .set_entry_predicate(|entry| !entry.path().ends_with("b.bin"))?;
    stage.goes("/r/src/b.bin");
    stage.answer("/r/src/b.bin", not_a_folder());
    stage.answer("/r/src", listing());
    assert!(stage.says("This file is not shown here"));
    assert_eq!(stage.selected(), [PathBuf::from("/r/src/.env")]);
    Ok(())
}

#[test]
fn a_path_that_cannot_be_opened_brings_the_field_back() {
    let mut stage = Stage::new();
    stage.goes("nope");
    stage.answer("/r/nope", error(ListingErrorKind::NotFound, "no nope"));
    assert_eq!(stage.field().as_deref(), Some("nope"));
    assert!(stage.says("no nope"));
    assert_eq!(stage.current(), Path::new("/r"));
    // The text goes on where it was, without the message, also at its start.
    press(&mut stage.ui, KeyCode::Home);
    press(&mut stage.ui, KeyCode::Enter);
    settle(&mut stage.ui);
    stage.answer("/r/nope", error(ListingErrorKind::NotFound, "no nope"));
    stage.ui.text_input("a").unwrap();
    settle(&mut stage.ui);
    assert_eq!(stage.field().as_deref(), Some("anope"));
    press(&mut stage.ui, KeyCode::Backspace);
    press(&mut stage.ui, KeyCode::End);
    stage.ui.text_input("2").unwrap();
    settle(&mut stage.ui);
    assert_eq!(stage.field().as_deref(), Some("nope2"));
    assert!(!stage.says("no nope"));
    press(&mut stage.ui, KeyCode::Enter);
    settle(&mut stage.ui);
    let denied = error(ListingErrorKind::PermissionDenied, "denied");
    stage.answer("/r/nope2", denied);
    assert!(stage.says("denied"));
    press(&mut stage.ui, KeyCode::Escape);
    settle(&mut stage.ui);
    assert_eq!(
        (stage.field(), stage.current()),
        (None, PathBuf::from("/r"))
    );
}

#[test]
fn going_elsewhere_gives_the_typed_path_up() {
    let mut stage = Stage::new();
    stage.goes("/slow");
    stage.files.navigate("/r/docs").unwrap();
    settle(&mut stage.ui);
    let late = stage.answer("/slow", Ok(Vec::new()));
    assert_eq!(late, ListingDelivery::Stale);
    assert_eq!(stage.current(), Path::new("/r/docs"));
    // So does another path.
    stage.goes("/slow");
    stage.goes("/other");
    assert_eq!(
        stage.answer("/slow", error(ListingErrorKind::Other, "late")),
        ListingDelivery::Stale
    );
    assert_eq!(stage.field(), None);
    stage.answer("/other", Ok(Vec::new()));
    assert_eq!(stage.current(), Path::new("/other"));
}

/// A name that is not UTF-8 is reached as a suggestion, exactly, and is never
/// put in the field, where editing would make it another path.
#[cfg(unix)]
#[test]
fn a_name_that_is_not_utf_8_stays_the_same_path() {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    let mut stage = Stage::new();
    let odd = Path::new("/r").join(OsStr::from_bytes(b"caf\xe9"));
    stage.files.refresh().unwrap();
    let listing = vec![DirectoryEntry::new(&odd, EntryKind::Directory)];
    stage.answer("/r", Ok(listing));
    stage.types("caf");
    press(&mut stage.ui, KeyCode::ArrowDown);
    press(&mut stage.ui, KeyCode::Enter);
    settle(&mut stage.ui);
    assert_eq!(stage.asked(), std::slice::from_ref(&odd));
    let request = stage.requests.borrow_mut().remove(0);
    stage
        .files
        .deliver(request.respond(Ok(Vec::new())))
        .unwrap();
    settle(&mut stage.ui);
    assert_eq!(stage.current(), odd);
    stage.open();
    assert_eq!(stage.field().as_deref(), Some(""));
    assert_eq!(stage.current(), odd);
}

#[test]
fn a_browser_with_a_relative_root_takes_paths_from_its_folder() {
    let mut stage = Stage::rooted("projects", |_| true.into());
    stage.answer("projects", Ok(vec![dir("projects/a")]));
    stage.open();
    assert_eq!(stage.field().as_deref(), Some(""));
    assert_eq!(stage.rows(), ["*a"]);
    stage.ui.text_input("a/b").unwrap();
    press(&mut stage.ui, KeyCode::Enter);
    settle(&mut stage.ui);
    stage.answer("projects/a/b", Ok(Vec::new()));
    assert_eq!(stage.current(), Path::new("projects/a/b"));

    let mut stage = Stage::rooted(".", |_| true.into());
    stage.answer(".", Ok(Vec::new()));
    stage.goes("README.md");
    stage.answer(
        "README.md",
        error(ListingErrorKind::NotADirectory, "not a directory"),
    );
    stage.answer(".", Ok(vec![file("./README.md")]));
    assert_eq!(stage.current(), Path::new("."));
    assert_eq!(stage.selected(), [PathBuf::from("./README.md")]);
}

#[test]
fn suggestions_that_arrive_after_a_failed_path_are_shown() {
    let mut stage = Stage::new();
    stage.goes("/x/d");
    stage.answer("/x/d", error(ListingErrorKind::NotFound, "no d"));
    assert!(stage.says("no d"));
    stage.answer("/x", Ok(vec![dir("/x/data")]));
    assert_eq!(stage.rows(), [&*native("*/x/d"), "data"]);
}

#[test]
fn a_withdrawn_permission_closes_the_field_and_gives_its_path_up() -> TestResult {
    let mut offered = None;
    let mut stage = Stage::offering(|ui| {
        let permission = ui.signal(true);
        offered = Some(permission.clone());
        permission.read_only().into()
    });
    let offered = offered.ok_or("a permission")?;
    stage.types("/etc");
    offered.set(false)?;
    settle(&mut stage.ui);
    assert_eq!(stage.field(), None);
    offered.set(true)?;
    settle(&mut stage.ui);
    stage.goes("/etc");
    offered.set(false)?;
    settle(&mut stage.ui);
    assert_eq!(stage.answer("/etc", Ok(Vec::new())), ListingDelivery::Stale);
    assert_eq!(stage.current(), Path::new("/r"));
    Ok(())
}
