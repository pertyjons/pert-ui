//! What names a component that has a name of the library's when the application
//! gives it none.
use crate::support::{noto_runtime, semantics_of};
use pert_ui::{commands::*, prelude::*, *};
use std::time::Duration;

type Checked<T = ()> = Result<T, Box<dyn std::error::Error>>;

struct Rows;
impl TableItems for Rows {
    fn len(&self) -> usize {
        0
    }
    fn key(&self, _: usize) -> Option<String> {
        None
    }
    fn cell(&self, _: usize, _: &str) -> Option<Element> {
        None
    }
}

fn text(text: &str) -> Element {
    Element::new(text, Label::new(text))
}

/// The name that inspection gives `element`, alone in an interface.
fn name(
    element: impl FnOnce(&Runtime) -> Checked<Element>,
    around: impl FnOnce(Element) -> Element,
) -> Checked<Option<String>> {
    let mut ui = noto_runtime();
    let element = element(&ui)?;
    let key = element.key().to_owned();
    let root = ui.mount_tree(Element::new("root", Column::new([around(element)])))?;
    ui.flush(Duration::ZERO)?;
    let id = crate::support::widget(&ui, &root, &key);
    Ok(semantics_of(&ui, &id).and_then(|semantics| semantics.name))
}

fn filter(ui: &Runtime) -> Checked<CollectionFilter> {
    let selection = ListSelection::new(ui, SelectionMode::Single);
    let columns = [TableColumn::new("name", "Name")];
    let table = TableController::new(ui, selection, columns, TableSource::new(Rows))?;
    Ok(CollectionFilter::new(ui, table, text("rows")))
}

fn history(ui: &Runtime) -> Checked<HistoryNavigator<u32>> {
    let history = NavigationHistory::new(ui)?;
    Ok(HistoryNavigator::new(ui, history, |_, _| Ok(()))?)
}

fn pick(ui: &Runtime) -> QuickPick {
    let controller = QuickPickController::new(ui);
    QuickPick::new(controller, text("anchor"), |_, _| Ok(PickChoice::Done))
}

type Describe = fn(&Runtime) -> Checked<Element>;

/// Every public component that reports a name of the library's. The part of a
/// `ToastHost` that shows toasts has one that cannot be replaced.
const DEFAULTS: [(&str, Describe); 9] = [
    ("Breadcrumb", |_| {
        let segments = [BreadcrumbSegment::new("home", "Home")];
        let row = Breadcrumb::new(segments, |_, _| Ok(()))?;
        Ok(Element::new("it", row))
    }),
    ("Filter", |ui| Ok(Element::new("it", filter(ui)?))),
    ("Color picker", |ui| {
        Ok(Element::new(
            "it",
            ColorPicker::new(ui.signal(Color::WHITE)),
        ))
    }),
    ("#ffffff", |_| {
        Ok(Element::new("it", ColorSwatch::new(Color::WHITE)))
    }),
    ("Command palette", |ui| {
        let controller = CommandPaletteController::new(ui);
        let palette = CommandPalette::new(controller, text("anchor"));
        Ok(Element::new("it", palette))
    }),
    ("File browser", |ui| {
        let selection = ListSelection::new(ui, SelectionMode::Single);
        let files = FileBrowserController::new_idle(ui, selection, ["/"], |_| {})?;
        Ok(Element::new("it", FileBrowser::new(&files, 24.0)?))
    }),
    ("Navigation history", |ui| {
        Ok(Element::new("it", history(ui)?))
    }),
    ("Quick pick", |ui| Ok(Element::new("it", pick(ui)))),
    ("Resize panes", |_| {
        let split = SplitPane::new(SplitAxis::LeftRight, text("left"), text("right"));
        Ok(Element::new("it", split))
    }),
];

#[test]
fn a_label_replaces_the_librarys_name() -> Checked {
    for (default, describe) in DEFAULTS {
        assert_eq!(name(describe, |it| it)?.as_deref(), Some(default));
        let labeled = name(describe, |it| it.with_label("Mine"))?;
        assert_eq!(labeled.as_deref(), Some("Mine"), "{default}");
        // Empty text is no label.
        let blank = name(describe, |it| it.with_label(""))?;
        assert_eq!(blank.as_deref(), Some(default));
        let field = |it| Element::new("field", Field::new(it).label("Outside"));
        assert_eq!(name(describe, field)?.as_deref(), Some("Outside"));
    }
    Ok(())
}

/// A name given to the component itself is the most specific one.
#[test]
fn a_chosen_name_is_kept_beside_a_label() -> Checked {
    let named: [Describe; 5] = [
        |ui| Ok(Element::new("it", filter(ui)?.name("Chosen"))),
        |ui| {
            let picker = ColorPicker::new(ui.signal(Color::WHITE)).name("Chosen");
            Ok(Element::new("it", picker))
        },
        |_| {
            let swatch = ColorSwatch::new(Color::WHITE).name("Chosen");
            Ok(Element::new("it", swatch))
        },
        |ui| Ok(Element::new("it", history(ui)?.name("Chosen"))),
        |ui| Ok(Element::new("it", pick(ui).name("Chosen"))),
    ];
    for describe in named {
        let name = name(describe, |it| it.with_label("Mine"))?;
        assert_eq!(name.as_deref(), Some("Chosen"));
    }
    Ok(())
}

/// The library's name comes back when a description no longer has its own, also
/// when the two read the same.
#[test]
fn a_description_can_give_up_its_name() -> Checked {
    let mut ui = noto_runtime();
    let (named, query) = (ui.signal(true), ui.signal(String::new()));
    let selection = ListSelection::new(&ui, SelectionMode::Single);
    let columns = [TableColumn::new("name", "Name")];
    let table = TableController::new(&ui, selection, columns, TableSource::new(Rows))?;
    let content = Dynamic::new(named.read_only(), move |_, named| {
        let filter = CollectionFilter::with_query(query.clone(), table.clone(), text("rows"));
        let filter = if *named {
            filter.name(StringRole::FilterName)
        } else {
            filter
        };
        Element::new("it", filter).with_label("Mine")
    });
    let root = ui.mount_tree(Element::new("root", content))?;
    for (chosen, expected) in [(true, "Filter"), (false, "Mine"), (true, "Filter")] {
        named.set(chosen)?;
        ui.flush(ui.now())?;
        let id = crate::support::widget(&ui, &root, "it");
        let name = semantics_of(&ui, &id).and_then(|semantics| semantics.name);
        assert_eq!(name.as_deref(), Some(expected));
    }
    Ok(())
}

/// Search and selection by name see what inspection reports.
#[test]
fn a_component_is_found_by_its_label() -> Checked {
    let mut ui = noto_runtime();
    let swatch = Element::new("it", ColorSwatch::new(Color::WHITE)).with_label("Track color");
    let split = |key: &str| {
        let pane = SplitPane::new(SplitAxis::LeftRight, text("left"), text("right"));
        Element::new(key, pane)
    };
    let splits = [split("plain"), split("labeled").with_label("Browser width")];
    let row = Column::new([swatch].into_iter().chain(splits));
    ui.mount_tree(Element::new("root", row))?;
    ui.flush(Duration::ZERO)?;
    // The library's name finds only the pane that has no other.
    for (query, count) in [
        ("Track color", 1),
        ("Browser width", 1),
        ("Resize panes", 1),
        ("Color picker", 0),
    ] {
        let mut search = ui.content_search(ContentQuery::new(query)?);
        let mut hits = 0;
        while !search.is_done() {
            hits += search.step(&ui)?.hits.len();
        }
        assert_eq!(hits, count, "{query}");
    }
    let found = |name: &str| {
        let selector = Selector::semantic(SemanticRole::Image, Some(name));
        let query = InspectionQuery::components(selector);
        ui.query(&query).components.len()
    };
    assert_eq!((found("Track color"), found("#ffffff")), (1, 0));
    Ok(())
}
