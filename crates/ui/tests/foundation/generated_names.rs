//! Every part a library composite generates and the user can operate has a name.
use pert_ui::{
    FileBrowser, FileBrowserController, FileDialog, FileDialogController, FileDialogMode,
    FileDialogRequest, FileFilter, *,
};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// The roles a user moves to and operates, or reads as a collection.
const OPERATED: [SemanticRole; 22] = [
    SemanticRole::Menu,
    SemanticRole::Notifications,
    SemanticRole::Readout,
    SemanticRole::Button,
    SemanticRole::Link,
    SemanticRole::Checkbox,
    SemanticRole::Switch,
    SemanticRole::RadioGroup,
    SemanticRole::SegmentedChoice,
    SemanticRole::Slider,
    SemanticRole::NumberInput,
    SemanticRole::TextInput,
    SemanticRole::SearchInput,
    SemanticRole::MultilineTextInput,
    SemanticRole::ComboBox,
    SemanticRole::ListBox,
    SemanticRole::List,
    SemanticRole::Tree,
    SemanticRole::Table,
    SemanticRole::Dialog,
    SemanticRole::Popover,
    SemanticRole::Splitter,
];

/// The visible operated parts without a name, as role and key.
fn unnamed(ui: &Runtime) -> Vec<(SemanticRole, String)> {
    let mut parts = Vec::new();
    for component in ui.inspect().components {
        let Some(semantics) = component.details.semantics else {
            continue;
        };
        // The owner of a menu wraps its trigger; its list is what takes focus.
        let owner =
            semantics.role == SemanticRole::Menu && !component.details.validation.interactive;
        if owner {
            continue;
        }
        let named = semantics.name.is_some_and(|name| !name.trim().is_empty());
        if component.visible && !named && OPERATED.contains(&semantics.role) {
            parts.push((semantics.role, component.key));
        }
    }
    parts
}
/// Whether a visible part has `role`, so a test knows its surface is open.
fn shows(ui: &Runtime, role: SemanticRole) -> bool {
    ui.inspect().components.iter().any(|component| {
        component.visible
            && component
                .details
                .semantics
                .as_ref()
                .is_some_and(|semantics| semantics.role == role)
    })
}
fn runtime() -> TestResult<Runtime> {
    let ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(1000.0, 800.0, 1.0)?)?;
    Ok(ui)
}
fn mount(ui: &mut Runtime, element: Element) -> TestResult<WidgetId> {
    let root = ui.mount_tree(element)?;
    crate::support::settle(ui);
    Ok(root)
}
fn content() -> Element {
    Element::new("content", Label::new("Content"))
}

#[test]
fn an_open_picker_and_palette_name_their_search_and_list() -> TestResult {
    let mut ui = runtime()?;
    let picker = QuickPickController::new(&ui);
    let pick = QuickPick::new(picker.clone(), content(), |_, _| Ok(PickChoice::Done));
    mount(&mut ui, Element::new("root", pick))?;
    picker.open(vec![PickItem::new("a", "A"), PickItem::new("b", "B")])?;
    crate::support::settle(&mut ui);
    assert!(shows(&ui, SemanticRole::SearchInput));
    assert_eq!(unnamed(&ui), []);

    let mut ui = runtime()?;
    ui.register_command("Save", CommandScope::Application, Vec::new(), |_, _| Ok(()))?;
    let palette = CommandPaletteController::new(&ui);
    mount(
        &mut ui,
        Element::new("root", CommandPalette::new(palette.clone(), content())),
    )?;
    let context = ui.command_context(CommandSource::KeyBinding);
    palette.open(&mut ui, &context)?;
    crate::support::settle(&mut ui);
    let search = ui
        .inspect()
        .components
        .into_iter()
        .filter_map(|component| component.details.semantics)
        .find(|semantics| semantics.role == SemanticRole::SearchInput)
        .and_then(|semantics| semantics.name);
    assert_eq!(search.as_deref(), Some("Command palette"));
    assert_eq!(unnamed(&ui), []);
    Ok(())
}

#[test]
fn an_open_chooser_names_its_search_and_options() -> TestResult {
    let mut ui = runtime()?;
    let options = [Choice::new(1_u8, "One"), Choice::new(2, "Two")];
    let chooser = MultiSelect::new(&ui, ui.signal(vec![1_u8]), options)?;
    let chooser = Element::new("chooser", chooser).with_label("Modes");
    let root = mount(&mut ui, Element::new("root", Column::new([chooser])))?;
    let chooser = ui.find(&root, &["chooser"])?.ok_or("chooser")?;
    let control = ui
        .find_exposed_part(&chooser, "control")?
        .ok_or("control")?;
    ui.focus(&control)?;
    crate::support::frame(&mut ui);
    crate::support::press(&mut ui, KeyCode::Enter);
    crate::support::settle(&mut ui);
    assert!(shows(&ui, SemanticRole::SearchInput));
    assert_eq!(unnamed(&ui), []);
    Ok(())
}

#[test]
fn a_color_picker_names_every_field() -> TestResult {
    let mut ui = runtime()?;
    let picker = ColorPicker::new(ui.signal(Color::WHITE)).text_entry(true);
    mount(&mut ui, Element::new("root", picker))?;
    assert!(shows(&ui, SemanticRole::NumberInput));
    assert_eq!(unnamed(&ui), []);
    Ok(())
}

#[test]
fn the_file_browser_and_dialog_name_every_part() -> TestResult {
    let mut ui = runtime()?;
    let selection = ListSelection::new(&ui, SelectionMode::Single);
    let files = FileBrowserController::new(&ui, selection, ["/r"], |_| {})?;
    let browser = FileBrowser::new(&files, 24.0)?.folder_filter(true);
    mount(&mut ui, Element::new("root", browser))?;
    assert_eq!(unnamed(&ui), []);

    for mode in [
        FileDialogMode::OpenFile,
        FileDialogMode::OpenFiles,
        FileDialogMode::ChooseFolder,
        FileDialogMode::SaveFile,
    ] {
        let mut ui = runtime()?;
        let dialog =
            FileDialogController::new(&ui, ["/r"], |_| {})?.on_file_operation(|_| Ok(()))?;
        let anchor = FileDialog::in_window(&ui, &dialog, content());
        mount(&mut ui, Element::new("root", anchor))?;
        dialog.open(FileDialogRequest::new(mode).filters([FileFilter::new(
            "txt",
            "Text",
            ["txt"],
        )?])?)?;
        crate::support::settle(&mut ui);
        assert!(shows(&ui, SemanticRole::Dialog), "{mode:?}");
        assert_eq!(unnamed(&ui), [], "{mode:?}");
    }
    Ok(())
}

#[test]
fn history_filters_and_menus_name_their_parts() -> TestResult {
    let mut ui = runtime()?;
    let history = NavigationHistory::new(&ui)?;
    history.visit("a", "A")?;
    history.visit("b", "B")?;
    let navigator = HistoryNavigator::new(&ui, history, |_, _| Ok(()))?;
    let root = mount(&mut ui, Element::new("root", navigator))?;
    let list = ui.find_descendant(&root, "list")?.ok_or("list")?;
    let center = ui.bounds(&list)?.ok_or("bounds")?.center();
    crate::support::click_at(&mut ui, center);
    crate::support::settle(&mut ui);
    assert!(shows(&ui, SemanticRole::SearchInput), "the list is open");
    assert_eq!(unnamed(&ui), []);

    let mut ui = runtime()?;
    let item = |key: &str| MenuItem::new(key, "Item", |_: &mut EventContext| Ok(()));
    let parts = vec![
        Element::new("menu", Menu::new(&ui, "File", vec![item("a")])?),
        Element::new(
            "bar",
            MenuBar::new(&ui, vec![MenuItem::submenu("b", "Edit", vec![item("c")])])?,
        ),
        Element::new(
            "split",
            SplitPane::new(
                SplitAxis::LeftRight,
                content(),
                Element::new("second", Label::new("Second")),
            ),
        ),
        Element::new(
            "crumbs",
            Breadcrumb::new([BreadcrumbSegment::new("a", "A")], |_, _| Ok(()))?,
        ),
        Element::new("swatch", ColorSwatch::new(Color::WHITE)),
        Element::new("chip", Chip::removable("Tag", |_| Ok(()))),
        Element::new(
            "section",
            Collapsible::new("Section", content()).expanded(true),
        ),
    ];
    let root = mount(&mut ui, Element::new("root", Column::new(parts)))?;
    assert_eq!(unnamed(&ui), []);
    let menu = ui.find(&root, &["menu"])?.ok_or("menu")?;
    let center = ui.bounds(&menu)?.ok_or("bounds")?.center();
    crate::support::click_at(&mut ui, center);
    crate::support::settle(&mut ui);
    assert_eq!(unnamed(&ui), []);
    Ok(())
}

#[test]
fn an_inline_field_in_text_mode_names_its_editor() -> TestResult {
    type Kind = fn(&Runtime) -> Element;
    let kinds: [(&str, Kind); 4] = [
        ("text", |ui| {
            let text = InlineText::new(ui.signal("Lead".to_owned()));
            Element::new("field", text).with_label("Track")
        }),
        ("text in a field", |ui| {
            let text = InlineText::new(ui.signal("Lead".to_owned()));
            Element::new(
                "outer",
                Field::new(Element::new("field", text)).label("Track"),
            )
        }),
        ("number", |ui| {
            let number = InlineInteger::new(ui.signal(5_i64)).label("Track");
            Element::new("field", number)
        }),
        ("readout", |_| {
            Element::new("field", InlineReadout::new("5").label("Track"))
        }),
    ];
    for (name, kind) in kinds {
        let mut ui = runtime()?;
        let field = kind(&ui);
        mount(&mut ui, Element::new("root", Column::new([field])))?;
        for key in [KeyCode::Tab, KeyCode::F2] {
            crate::support::press(&mut ui, key);
            crate::support::settle(&mut ui);
        }
        let editor = ui
            .inspect()
            .components
            .into_iter()
            .find(|component| component.visible && component.key == "editor")
            .ok_or(name)?;
        assert!(editor.focused, "{name}");
        let semantics = editor.details.semantics.ok_or(name)?;
        assert_eq!(semantics.name.as_deref(), Some("Track"), "{name}");
        assert_eq!(unnamed(&ui), [], "{name}");
    }
    Ok(())
}

#[test]
fn an_open_dropdown_and_a_toast_have_names() -> TestResult {
    let mut ui = runtime()?;
    let options = [Choice::new(1_u8, "One"), Choice::new(2, "Two")];
    let select = InlineSelect::new(&ui, ui.signal(1_u8), options)?.label("Mode");
    let root = mount(
        &mut ui,
        Element::new("root", Column::new([Element::new("select", select)])),
    )?;
    let select = ui.find(&root, &["select"])?.ok_or("select")?;
    let center = ui.bounds(&select)?.ok_or("bounds")?.center();
    crate::support::click_at(&mut ui, center);
    crate::support::settle(&mut ui);
    assert!(shows(&ui, SemanticRole::ListBox));
    assert_eq!(unnamed(&ui), []);

    let mut ui = runtime()?;
    let toasts = ToastController::new(&ui);
    let host = ToastHost::new(toasts.clone(), content());
    mount(&mut ui, Element::new("root", host))?;
    toasts.push(Toast::new("Saved"))?;
    crate::support::settle(&mut ui);
    assert!(shows(&ui, SemanticRole::Notifications));
    assert_eq!(unnamed(&ui), []);
    Ok(())
}

#[test]
fn an_editor_in_a_field_has_its_error_and_is_found_by_its_name() -> TestResult {
    let mut ui = runtime()?;
    let text = InlineText::new(ui.signal("Lead".to_owned()));
    let field = Field::new(Element::new("field", text))
        .label("Track")
        .status(FieldStatus::error("Required"));
    mount(
        &mut ui,
        Element::new("root", Column::new([Element::new("outer", field)])),
    )?;
    for key in [KeyCode::Tab, KeyCode::F2] {
        crate::support::press(&mut ui, key);
        crate::support::settle(&mut ui);
    }
    let whole = ui
        .inspect()
        .components
        .into_iter()
        .find(|component| component.focused)
        .ok_or("focus")?;
    let query = InspectionQuery::components(Selector::Focused).detail(Detail::Semantics);
    let asked = ui
        .query(&query)
        .components
        .into_iter()
        .next()
        .ok_or("query")?;
    for component in [whole, asked] {
        let semantics = component.details.semantics.ok_or("semantics")?;
        assert_eq!(semantics.name.as_deref(), Some("Track"));
        assert_eq!(semantics.description.as_deref(), Some("Required"));
        assert!(semantics.invalid);
    }
    Ok(())
}

#[test]
fn content_search_finds_a_dropdown_by_the_name_of_its_field() -> TestResult {
    let mut ui = runtime()?;
    let select = Select::new(&ui, ui.signal(1_u8), [Choice::new(1_u8, "One")])?;
    let field = Field::new(Element::new("select", select)).label("Mode");
    mount(&mut ui, Element::new("root", field))?;
    let named = ui.inspect().components.into_iter().any(|component| {
        component.details.semantics.is_some_and(|semantics| {
            semantics.role == SemanticRole::ComboBox && semantics.name.as_deref() == Some("Mode")
        })
    });
    assert!(named);
    let hits = ui
        .content_search(ContentQuery::new("Mode")?)
        .step(&ui)?
        .hits;
    assert!(
        hits.iter()
            .any(|hit| hit.role == Some(SemanticRole::ComboBox) && hit.field == ContentField::Name),
        "{hits:?}"
    );
    Ok(())
}

#[test]
fn an_outer_warning_leaves_the_error_of_a_field_inside_it() -> TestResult {
    let mut ui = runtime()?;
    let text = TextField::new(ui.signal("Lead".to_owned()));
    let inner = Field::new(Element::new("text", text))
        .label("Port")
        .status(FieldStatus::error("Required"));
    let outer = Field::new(Element::new("inner", inner))
        .label("Network")
        .status(FieldStatus::warning("Check the network"));
    mount(&mut ui, Element::new("root", outer))?;
    let semantics = ui
        .inspect()
        .components
        .into_iter()
        .find(|component| component.key == "text")
        .and_then(|component| component.details.semantics)
        .ok_or("text")?;
    assert_eq!(semantics.name.as_deref(), Some("Port"));
    assert_eq!(semantics.description.as_deref(), Some("Required"));
    assert!(semantics.invalid && !semantics.warning);
    Ok(())
}

/// A library text knows what the installed table says before it is read, so an
/// element labelled with it can be found while it is hidden.
#[test]
fn a_hidden_elements_library_label_is_found_in_the_installed_language() {
    let mut ui = crate::support::noto_runtime();
    let settings = ui.ui_settings();
    let strings = UiStrings::english()
        .with_text(StringRole::FileBrowserFolders, "Mappar")
        .unwrap();
    settings.set_strings(strings).unwrap();
    let label = settings.library_text(None, StringRole::FileBrowserFolders);
    let shown = ui.signal(false);
    let field = SearchField::new(ui.signal(String::new()));
    let folders = Element::new("folders", field).with_label(label);
    ui.mount_tree(Element::new(
        "view",
        View::new(folders).visible_signal(shown),
    ))
    .unwrap();
    ui.flush(ui.now()).unwrap();
    let query = ContentQuery::new("Mappar").unwrap();
    let found = ui.content_search(query).step(&ui).unwrap();
    assert_eq!(found.hits.len(), 1);
}

/// An application's binding is not known before the runtime reads it: neither
/// the text nor the styled content of the label is there.
#[test]
fn an_unread_label_binding_gives_no_label() {
    let ui = crate::support::noto_runtime();
    let field = || Element::new("field", SearchField::new(ui.signal(String::new())));
    let bound = field().with_label(ui.signal(RichText::new().text("Find")));
    assert_eq!((bound.label(), bound.rich_label()), (None, None));
    let library = ui.ui_settings().library_text(None, StringRole::WindowClose);
    assert_eq!(field().with_label(library).label(), Some("Close window"));
}
