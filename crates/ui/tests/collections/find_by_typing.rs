//! Finding a row of a list or a tree by typing the start of its text.
use crate::support::{self, press, settle};
use pert_ui::*;
use std::time::Duration;

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// Rows keyed by their names; one that starts with `!` offers no text.
struct Names(Vec<&'static str>);
impl ListItems for Names {
    fn len(&self) -> usize {
        self.0.len()
    }
    fn key(&self, index: usize) -> Option<String> {
        self.0.get(index).map(|name| (*name).to_owned())
    }
    fn text(&self, index: usize) -> Option<String> {
        self.key(index).filter(|name| !name.starts_with('!'))
    }
    fn build(&self, index: usize) -> Option<RowItem> {
        Some(Label::new(self.key(index)?).into())
    }
}
impl TreeItems for Names {
    fn roots(&self) -> Vec<String> {
        vec!["Folder".to_owned()]
    }
    fn children(&self, key: &str) -> Vec<String> {
        if key == "Folder" {
            self.0.iter().map(|name| (*name).to_owned()).collect()
        } else {
            Vec::new()
        }
    }
    fn can_expand(&self, key: &str) -> bool {
        key == "Folder"
    }
    fn text(&self, key: &str) -> Option<String> {
        Some(key.to_owned())
    }
    fn build(&self, key: &str) -> Option<RowItem> {
        Some(Label::new(key).into())
    }
}

const NAMES: [&str; 7] = [
    "alpha",
    "Beta",
    "!bare",
    "blue sky",
    "blues",
    "Ärla",
    "New folder",
];

struct Stage {
    ui: Runtime,
    items: Signal<ListSource>,
    selection: ListSelection,
    list: WidgetId,
}
impl Stage {
    fn new(describe: impl FnOnce(VirtualList) -> VirtualList) -> Self {
        let mut ui = support::noto_runtime();
        ui.set_viewport(Viewport::new(200.0, 60.0, 1.0).unwrap())
            .unwrap();
        let items = ui.signal(ListSource::new(Names(NAMES.to_vec())));
        let selection = ListSelection::new(&ui, SelectionMode::Multiple);
        let list = VirtualList::new(&items, 20.0)
            .unwrap()
            .selection(selection.clone());
        let list = ui.mount_tree(Element::new("list", describe(list))).unwrap();
        settle(&mut ui);
        ui.focus(&list).unwrap();
        Self {
            ui,
            items,
            selection,
            list,
        }
    }
    fn finding() -> Self {
        Self::new(|list| list.find_by_typing(true))
    }
    /// Types `text` a character at a time, and returns the active row.
    #[track_caller]
    fn types(&mut self, text: &str) -> String {
        for character in text.chars() {
            self.ui.text_input(&character.to_string()).unwrap();
        }
        self.active()
    }
    fn selected(&self) -> Vec<String> {
        let selected = self.selection.selected().get().unwrap();
        selected.iter().cloned().collect()
    }
    fn active(&self) -> String {
        self.selection.active().get().unwrap().unwrap_or_default()
    }
    fn wait(&mut self, milliseconds: u64) {
        let now = self.ui.now() + Duration::from_millis(milliseconds);
        self.ui.flush(now).unwrap();
    }
}

#[test]
fn typing_moves_to_the_next_row_that_starts_with_the_text() {
    let mut stage = Stage::finding();
    assert_eq!(stage.types("bl"), "blue sky");
    // It is selected alone and scrolled into view, as by an arrow key.
    assert_eq!(stage.selected(), ["blue sky"]);
    settle(&mut stage.ui);
    let row = stage.ui.find_descendant(&stage.list, "blue sky").unwrap();
    let row = stage.ui.bounds(&row.unwrap()).unwrap().unwrap();
    assert!(row.y() + row.height() <= 60.0);
    // More text narrows from the row found, and no match leaves it.
    assert_eq!(stage.types("ues"), "blues");
    assert_eq!(stage.types("x"), "blues");
    // Case is ignored, also outside ASCII, and the search wraps around.
    stage.wait(1001);
    assert_eq!(stage.types("ä"), "Ärla");
    stage.wait(1001);
    assert_eq!(stage.types("AL"), "alpha");
}

#[test]
fn one_character_again_steps_through_its_rows() {
    let mut stage = Stage::finding();
    // A row without text is passed over.
    assert_eq!(stage.types("b"), "Beta");
    assert_eq!(stage.types("b"), "blue sky");
    assert_eq!(stage.types("b"), "blues");
    assert_eq!(stage.types("b"), "Beta");
    // After a pause it starts over, from the row after the active one.
    stage.wait(1001);
    assert_eq!(stage.types("b"), "blue sky");
    // Within it, another character still extends the search.
    stage.wait(1000);
    assert_eq!(stage.types("l"), "blue sky");
}

#[test]
fn space_belongs_to_a_running_search_and_selects_otherwise() {
    let mut stage = Stage::finding();
    assert_eq!(stage.types("blue"), "blue sky");
    stage.types("s");
    assert_eq!(stage.active(), "blues");
    stage.wait(1001);
    stage.types("new");
    // The host delivers no text for a key the list handled.
    press(&mut stage.ui, KeyCode::Space);
    assert_eq!(stage.types("f"), "New folder");
    assert_eq!(stage.selected(), ["New folder"]);
    stage.wait(1001);
    press(&mut stage.ui, KeyCode::Space);
    assert!(stage.selected().is_empty());
    assert_eq!(stage.types(" "), "New folder", "a space starts nothing");
}

#[test]
fn a_navigation_key_lost_focus_and_other_rows_end_the_search() -> TestResult {
    let mut stage = Stage::finding();
    stage.types("b");
    press(&mut stage.ui, KeyCode::Home);
    assert_eq!(stage.types("l"), "alpha", "nothing starts with l");
    stage.wait(1001);
    stage.types("b");
    testing::Driver::new(&mut stage.ui).clear_focus()?;
    settle(&mut stage.ui);
    stage.ui.focus(&stage.list)?;
    assert_eq!(stage.types("l"), "Beta");
    // The same rows in a new source go on, other rows do not.
    stage.wait(1001);
    stage.types("b");
    assert_eq!(stage.active(), "blue sky");
    let source = |names: &[&'static str]| ListSource::new(Names(names.to_vec()));
    stage.items.set(source(&["blue sky", "blues"]))?;
    settle(&mut stage.ui);
    assert_eq!(stage.types("lues"), "blues");
    stage.items.set(source(&["lion", "bluest"]))?;
    settle(&mut stage.ui);
    assert_eq!(stage.types("l"), "lion");
    stage.items.set(source(&[]))?;
    settle(&mut stage.ui);
    stage.types("l");
    Ok(())
}

#[test]
fn a_list_finds_nothing_unless_asked_and_a_text_handler_comes_first() {
    let mut plain = Stage::new(|list| list);
    assert_eq!(plain.types("b"), "");
    let mut stage = Stage::new(|list| list.find_by_typing(true).on_text_input(|_, _| Ok(())));
    assert_eq!(stage.types("b"), "");
}

#[test]
fn a_tree_finds_the_nodes_it_shows() -> TestResult {
    let mut ui = support::noto_runtime();
    ui.set_viewport(Viewport::new(200.0, 100.0, 1.0)?)?;
    let selection = ListSelection::new(&ui, SelectionMode::Single);
    let source = TreeSource::new(Names(NAMES.to_vec()));
    let state = TreeController::new(&ui, selection.clone(), source)?;
    let tree = Tree::new(&state, 20.0)?.find_by_typing(true);
    let tree = ui.mount_tree(Element::new("tree", tree))?;
    settle(&mut ui);
    ui.focus(&tree)?;
    ui.text_input("b")?;
    assert_eq!(selection.active().get()?, None, "its parent is collapsed");
    ui.text_input("f")?;
    ui.flush(ui.now() + Duration::from_secs(2))?;
    ui.text_input("f")?;
    assert_eq!(selection.active().get()?.as_deref(), Some("Folder"));
    // Expanding is a navigation key too.
    press(&mut ui, KeyCode::ArrowRight);
    ui.text_input("b")?;
    assert_eq!(selection.active().get()?.as_deref(), Some("Beta"));
    Ok(())
}
