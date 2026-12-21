//! Application compositions with no local spacing corrections.
use super::{Error, runtime, save};
use pert_ui::{cpu::CpuRenderer, *};
use pert_ui_extras::{document::*, *};
use std::{cell::RefCell, num::NonZeroU32, rc::Rc};

fn button(key: &str, title: &'static str) -> Element {
    Button::new(title, |_| Ok(())).key(key)
}

fn properties(ui: &Runtime) -> Element {
    PropertyGrid::new([
        Property::new(
            "name",
            "Name",
            InlineText::new(ui.signal("Reading room".to_owned())).key("title"),
        ),
        Property::new(
            "copies",
            "Copies",
            InlineInteger::new(ui.signal(3)).key("count"),
        ),
        Property::new(
            "enabled",
            "Show in sidebar",
            Row::new([InlineToggle::new(ui.signal(true), "Visible")
                .icon(Icon::Check)
                .key("toggle")])
            .key("visibility"),
        ),
    ])
    .key("properties")
}

fn toolbar(ui: &Runtime) -> Result<Element, Error> {
    Ok(Toolbar::new(
        ui,
        [
            ToolGroup::new(
                "file",
                [
                    Button::icon(Icon::Refresh, "Reload", |_| Ok(())).key("refresh"),
                    button("save", "Save"),
                ],
            ),
            ToolGroup::separator("line"),
            ToolGroup::new(
                "filter",
                [
                    SearchField::new(ui.signal(String::new())).key("search"),
                    Select::new(
                        ui,
                        ui.signal(0_u8),
                        [Choice::new(0, "All notes"), Choice::new(1, "Favorites")],
                    )?
                    .key("scope"),
                ],
            ),
            ToolGroup::spacer("space"),
            ToolGroup::new(
                "actions",
                [Button::new("Share", |_| Ok(())).disabled().key("share")],
            ),
        ],
    )?
    .key("bar"))
}

struct Notes;
impl ListItems for Notes {
    fn len(&self) -> usize {
        3
    }
    fn key(&self, i: usize) -> Option<String> {
        ["Work", "Reading room", "Personal"]
            .get(i)
            .map(|s| s.to_string())
    }
    fn build(&self, i: usize) -> Option<RowItem> {
        let k = self.key(i)?;
        Some(
            Container::control(Label::new(k.clone()).key("note-title"))
                .key(k)
                .into(),
        )
    }
    fn index_of(&self, key: &str) -> Option<usize> {
        (0..self.len()).find(|&i| self.key(i).as_deref() == Some(key))
    }
}

fn mount(ui: &mut Runtime, case: &str) -> Result<Option<ParameterHost<f32>>, Error> {
    let mut host = None;
    let view = match case {
        "settings" | "error" => {
            let dialog = DialogController::new(ui);
            let mut field = Field::new(
                TextField::new(ui.signal(if case == "error" {
                    String::new()
                } else {
                    "Sam".into()
                }))
                .key("input"),
            )
            .label("Display name")
            .help("Shown beside shared notes.");
            if case == "error" {
                field = field.status(FieldStatus::error("Enter a name."));
            }
            let content = Column::new([
                Label::new("Settings")
                    .style(TextStyle::Heading)
                    .key("heading"),
                Form::new([
                    field.key("field"),
                    Field::new(TextField::new(ui.signal("Home".to_owned())).key("input"))
                        .label("Workspace")
                        .key("workspace"),
                ])
                .key("form"),
                Checkbox::new(ui.signal(true), "Restore open notes on startup").key("restore"),
                Row::new([button("cancel", "Cancel"), button("save", "Save")])
                    .justify(Justify::End)
                    .key("actions"),
            ])
            .key("content");
            ui.mount_tree(
                Dialog::new(dialog.clone(), button("open", "Settings"), content).key("dialog"),
            )?;
            ui.flush(ui.now())?;
            dialog.open()?;
            return Ok(None);
        }
        "toolbar" => Column::new([toolbar(ui)?, Label::new("Recently opened").key("recent")])
            .align(Align::Stretch)
            .key("workspace"),
        "validation" => {
            let field = |key, label: &'static str, status| {
                Field::new(TextField::new(ui.signal(String::new())).key("input"))
                    .label(label)
                    .status(status)
                    .key(key)
            };
            let root = ui.mount_tree(
                Container::page(
                    Column::new([
                        field("title", "Title", FieldStatus::warning("Check the title.")),
                        field("name", "Display name", FieldStatus::error("Enter a name.")),
                        field("code", "Code", FieldStatus::warning("Check the code.")),
                    ])
                    .align(Align::Stretch)
                    .key("fields"),
                )
                .key("page"),
            )?;
            ui.flush(ui.now())?;
            ui.focus(
                &ui.find(&root, &["fields", "title", "input"])?
                    .ok_or("missing warning input")?,
            )?;
            return Ok(None);
        }
        "master" => {
            let selection = ListSelection::new(ui, SelectionMode::Single);
            selection.set_active(Some("Reading room".into()))?;
            SplitPane::new(
                SplitAxis::LeftRight,
                VirtualList::estimated(
                    ui.signal(ListSource::new(Notes)),
                    MetricRole::ControlHeight,
                )?
                .selection(selection)
                .key("notes"),
                Group::titled("Note details", properties(ui)).key("details"),
            )
            .key("split")
        }
        "files" | "empty" => {
            let queue = Rc::new(RefCell::new(Vec::new()));
            let sink = queue.clone();
            let controller = FileBrowserController::new(
                ui,
                ListSelection::new(ui, SelectionMode::Single),
                ["/Notes"],
                move |r| sink.borrow_mut().push(r),
            )?;
            ui.mount_tree(
                FileBrowser::new(&controller, MetricRole::ControlHeight)?
                    .folder_filter(true)
                    .key("browser"),
            )?;
            ui.flush(ui.now())?;
            let requests = std::mem::take(&mut *queue.borrow_mut());
            if requests.is_empty() {
                return Err("no directory requested".into());
            }
            for r in requests {
                let entries = if case == "empty" {
                    Vec::new()
                } else {
                    vec![
                        DirectoryEntry::new("/Notes/Archive", EntryKind::Directory),
                        DirectoryEntry::new("/Notes/Book reviews.txt", EntryKind::File),
                        DirectoryEntry::new(
                            "/Notes/Reading list for next semester.txt",
                            EntryKind::File,
                        ),
                    ]
                };
                controller.deliver(r.respond(Ok(entries)))?;
            }
            return Ok(None);
        }
        "properties" => properties(ui),
        "dashboard" => Wrap::new(
            ["In progress", "Recently edited", "Shared with me"]
                .into_iter()
                .zip(["Project outline", "Reading list", "Design notes"])
                .map(|(title, body)| {
                    Group::titled(
                        title,
                        Column::new([
                            Label::new(body).key("title"),
                            Link::new("Open", |_| Ok(())).key("open"),
                        ])
                        .key("details"),
                    )
                    .key(title)
                }),
        )
        .key("cards"),
        "editor" => {
            let menu = MenuBar::new(
                ui,
                vec![
                    MenuItem::submenu(
                        "file",
                        "File",
                        vec![MenuItem::new("save", "Save", |_| Ok(()))],
                    ),
                    MenuItem::submenu(
                        "edit",
                        "Edit",
                        vec![MenuItem::new("copy", "Copy", |_| Ok(()))],
                    ),
                ],
            )?;
            let doc = Document::edit(ui.signal(TextDocument::new(
                "Reading list\n\nThe left hand of darkness\nThe dispossessed",
            )?))
            .line_numbers(true);
            Column::new([
                menu.key("menu"),
                Tabs::new([
                    Tab::new("draft", "Reading.txt", doc.key("doc")),
                    Tab::new("new", "Untitled", Label::new("").key("empty")),
                ])
                .key("tabs")
                .with_grow(1),
                Container::page(Label::new("Plain text").key("format")).key("status"),
            ])
            .align(Align::Stretch)
            .key("editor")
        }
        "plot" => {
            use pert_ui_extras::plot::*;
            let axis = PlotAxis::linear(0., 10.)?;
            let series = PlotSeries::line(
                PlotSeriesId::new(),
                [(0., 2.), (3., 5.), (5., 8.), (7., 4.), (10., 6.)],
            )?;
            let plot = Plot::new(axis, axis, [series])?
                .annotation(PlotAnnotation::at(5., 8.)?.label("Peak").value("8"))
                .annotation(
                    PlotAnnotation::at(7., 4.)?
                        .label("After adjustment")
                        .value("4"),
                );
            let queue = ToastController::new(ui);
            let _receipt = queue
                .push(Toast::new("Updated the displayed interval").action("Undo", |_| Ok(())))?;
            ToastHost::new(queue, Container::page(plot.key("chart")).key("page")).key("host")
        }
        "menu" => {
            let recent = ["Project outline", "Reading list", "Design notes"];
            let mut rows: Vec<_> = recent
                .into_iter()
                .map(|name| MenuItem::new(name, name, |_| Ok(())).leading_icon(Icon::Refresh))
                .collect();
            rows.push(MenuItem::separator());
            rows.push(MenuItem::new("clear", "Clear recent notes", |_| Ok(())));
            let menu = Menu::with_state(ui.signal(true), "Recent notes", rows)?;
            Container::page(Column::new([menu.key("recent")]).key("column")).key("page")
        }
        "compact" => {
            let (level, owner) = ui.parameter(
                ParameterId::new(1, 1, "level")?,
                ParameterSpec::new("Level", 0., 100., 40.)?,
            )?;
            host = Some(owner);
            let range = ui.signal(SliderRange::stepped(0, 100, 20, 60, NonZeroU32::MIN)?);
            Group::titled(
                "Levels",
                Wrap::new([
                    Knob::new(level.clone()).show_value(true).key("knob"),
                    Fader::new(level.clone()).key("fader"),
                    Slider::new(level).key("slider"),
                    RangeSlider::new(ui, range, "Interval")?.key("range"),
                ])
                .key("controls"),
            )
            .key("panel")
        }
        _ => return Err("unknown scene".into()),
    };
    let view = match case {
        "toolbar" | "properties" | "dashboard" | "compact" => Container::page(view).key("page"),
        _ => view,
    };
    ui.mount_tree(view)?;
    Ok(host)
}

fn check_scene(ui: &Runtime, case: &str) -> Result<(), Error> {
    if !matches!(case, "master" | "properties" | "editor" | "compact") {
        return Ok(());
    }
    let snapshot = ui.inspect();
    let visible = |key: &str| {
        snapshot
            .components
            .iter()
            .find(|c| c.visible && c.key == key)
            .ok_or_else(|| format!("missing {case}/{key}"))
    };
    let rect = |key: &str| {
        visible(key)?
            .details
            .box_model
            .border_box
            .ok_or_else(|| format!("missing bounds for {case}/{key}"))
    };
    if case == "master" {
        let mut rows = 0;
        for title in snapshot
            .components
            .iter()
            .filter(|c| c.visible && c.key == "note-title")
        {
            let parent = snapshot
                .components
                .iter()
                .find(|c| Some(c.id) == title.parent)
                .ok_or("missing note row")?;
            let [x, y, _, h] = parent
                .details
                .box_model
                .border_box
                .ok_or("missing row bounds")?;
            let [tx, ty, _, th] = title
                .details
                .box_model
                .border_box
                .ok_or("missing title bounds")?;
            if tx - x <= ty - y || ty <= y || ((ty - y) * 2. + th - h).abs() > 1. {
                return Err(format!("note title not inset and centered in {}", parent.key).into());
            }
            rows += 1;
        }
        assert_eq!(rows, Notes.len());
    }
    match case {
        "master" | "properties" => {
            let [_, _, w, h] = rect("toggle")?;
            assert!((w - h).abs() <= 1., "stretched icon toggle in {case}");
        }
        "editor" => {
            let [x, y, _, h] = rect("status")?;
            let [tx, ty, _, th] = rect("format")?;
            assert!(tx > x && ty > y && ty + th < y + h, "status touches edge");
        }
        "compact" => {
            for key in ["knob", "fader", "slider", "range"] {
                let state = visible(key)?
                    .details
                    .semantics
                    .as_ref()
                    .ok_or("missing semantics")?;
                assert!(!state.disabled && !state.read_only, "inactive {key}");
            }
        }
        _ => {}
    }
    Ok(())
}

pub(super) fn capture(mode: ThemeMode) -> Result<(), Error> {
    for case in [
        "settings",
        "error",
        "validation",
        "toolbar",
        "master",
        "files",
        "empty",
        "properties",
        "dashboard",
        "editor",
        "compact",
        "plot",
        "menu",
    ] {
        let mut ui = runtime(mode, Density::Standard, 1., 1280., 800.)?;
        let _host = mount(&mut ui, case)?;
        let mut original = None;
        for (width, height, zoom, variant) in [
            (1280., 800., 1., "normal"),
            (640., 480., 1., "small"),
            (640., 480., 1.25, "zoom"),
            (1600., 900., 1., "wide"),
            (1280., 800., 1., "return"),
        ] {
            ui.ui_settings().set_zoom(UiZoom::new(zoom)?)?;
            ui.set_viewport(Viewport::new(width, height, 1.)?)?;
            ui.flush(ui.now())?;
            let image = CpuRenderer::new().render(&ui.paint()?)?;
            check_scene(&ui, case)?;
            let name = format!("{mode:?}-Standard-ref-{case}-{variant}");
            if variant == "return" {
                if original.as_deref() != Some(image.pixels()) {
                    return Err(format!("frame changed after restoring {name}").into());
                }
                println!("{name} restored=true");
            } else {
                if variant == "normal" {
                    original = Some(image.pixels().to_vec());
                }
                save(&name, image.width(), image.height(), image.pixels())?;
            }
        }
    }
    Ok(())
}
