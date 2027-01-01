//! The Tool windows page: a small workspace with tools on every edge and the
//! switches that decide what its user may rearrange, and a nested layout.
use crate::card::{Beside, switch};
use crate::code::CodeView;
use crate::gallery::{intro, label, section, wide_page};
use pert_ui::prelude::*;
use pert_ui::windowing::*;
use pert_ui_extras::document::{Document, TextDocument};

const HELP: &str = "Open tools from the stripes, drag a divider, and use a panel's three-dot menu or a stripe button's context menu to move, overlay or float it. Log can also fill the layout.";
const MAXIMIZE_HELP: &str = "Build output is cramped at its edge. Press the arrows in its header, beside the three-dot menu, to let it fill the layout. Press them again to put it back.";
const MAXIMIZE_TRY: &str = "Type 3 in Filter or scroll first: it is still so afterwards. The toolbar stays, since it is outside the layout. Notes did not ask for the button.";
const NESTED_HELP: &str = "Structure holds a second layout. Escape in its Outline returns to the inner editor, and a reveal opens both.";

/// A file of the sample workspace, with what the editor shows.
struct SampleFile {
    path: &'static str,
    kind: &'static str,
    lines: &'static str,
    text: &'static str,
}
const FILES: [SampleFile; 4] = [
    SampleFile {
        path: "src/main.rs",
        kind: "Rust source",
        lines: "3",
        text: "fn main() {\n    layout::run();\n}",
    },
    SampleFile {
        path: "src/layout.rs",
        kind: "Rust source",
        lines: "4",
        text: "pub fn run() {\n    // TODO: restore the workspace\n    todo!()\n}",
    },
    SampleFile {
        path: "docs/layout.md",
        kind: "Markdown",
        lines: "2",
        text: "# Layout\nTools dock at the edges.",
    },
    SampleFile {
        path: "README.md",
        kind: "Markdown",
        lines: "2",
        text: "# Midnight Copper\nAmiga 500 demo • 512 KB • PAL",
    },
];
/// The sample file at `path`, or a stand-in for a selected folder.
fn file(path: &str) -> &'static SampleFile {
    FILES
        .iter()
        .find(|file| file.path == path)
        .unwrap_or(&SampleFile {
            path: "",
            kind: "Folder",
            lines: "",
            text: "",
        })
}
fn name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}
/// What the Problems tool lists for a file.
fn problems(path: &str) -> Vec<&'static str> {
    match path {
        "src/layout.rs" => vec!["2: a TODO is left", "3: todo!() panics"],
        "docs/layout.md" => vec!["1: the title repeats the file name"],
        _ => Vec::new(),
    }
}

/// Tool content is edge to edge in its panel, so the page pads its own.
fn padded(key: &str, content: impl IntoIterator<Item = Element>) -> Element {
    Container::new(Column::new(content).key("content"))
        .padding(MetricRole::GroupPadding)
        .key(key)
}

fn edge_name(edge: ToolEdge) -> &'static str {
    match edge {
        ToolEdge::Left => "left",
        ToolEdge::Right => "right",
        ToolEdge::Top => "top",
        ToolEdge::Bottom => "bottom",
    }
}

/// A change as a sentence, from the fields its kind fills in.
fn sentence(change: &ToolWindowChange) -> String {
    // The page's keys are its titles in lower case.
    let mut tool = change.key.clone();
    if let Some(first) = tool.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    let what = match change.kind {
        ToolWindowChangeKind::Placement => {
            let group = match change.group {
                StripeGroup::Start => "start",
                StripeGroup::End => "end",
            };
            format!(
                "moved to the {} edge, {group} group",
                edge_name(change.edge)
            )
        }
        ToolWindowChangeKind::Mode => match change.mode {
            ToolWindowMode::Floating => "floated".to_owned(),
            ToolWindowMode::Window => "set to open in its own window".to_owned(),
            _ if change.overlay => "made an overlay".to_owned(),
            _ => "docked".to_owned(),
        },
        // A change carries the tool window's whole geometry, not which part
        // of it moved, so the sentence says what it is now.
        ToolWindowChangeKind::Geometry if change.mode == ToolWindowMode::Floating => {
            match change.floating {
                Some(frame) => format!("given a {} × {} frame", frame.width(), frame.height()),
                None => "returned to its default frame".to_owned(),
            }
        }
        ToolWindowChangeKind::Geometry => {
            let extent = change
                .extent
                .map_or("default".to_owned(), |extent| extent.to_string());
            let split = change.group_split.map_or("equal".to_owned(), |share| {
                format!("{:.0} %", share.get() * 100.0)
            });
            format!("resized (extent {extent}, split {split})")
        }
        ToolWindowChangeKind::Maximization if change.maximized => "maximized".to_owned(),
        ToolWindowChangeKind::Maximization => "returned to its place".to_owned(),
        _ if change.expanded => "expanded".to_owned(),
        _ => "collapsed".to_owned(),
    };
    let who = match change.origin {
        ChangeOrigin::User => "the user",
        ChangeOrigin::Restore => "a restore",
        _ => "the application",
    };
    format!("{tool} was {what} by {who}.")
}

/// What the page's switches allow: each permission, unless Locked denies all.
struct Allowed {
    lock: Element,
    switches: Vec<Element>,
    locked: ReadSignal<bool>,
}
impl Allowed {
    fn new(ui: &Runtime) -> Result<Self, RuntimeError> {
        let locked = ui.signal(false);
        Ok(Self {
            lock: switch("Locked", &locked),
            switches: Vec::new(),
            locked: locked.read_only().map(|locked| !locked)?,
        })
    }
    /// A switch titled `title` and the permission it grants.
    fn permission(&mut self, ui: &Runtime, title: &str) -> Permission {
        let allowed = ui.signal(true);
        self.switches.push(switch(title, &allowed));
        Permission::from(&allowed).and(&self.locked)
    }
}

/// One tool window that can fill its layout, one that cannot, and a toolbar
/// around them whose button does the same as the one in the header.
fn maximize_example(ui: &Runtime) -> Result<Element, RuntimeError> {
    let filter = ui.signal(String::new());
    let lines = Dynamic::new(filter.read_only(), |_, filter| {
        let lines = (1..=40).filter_map(|step| {
            let text = format!("[{step:>2}/40] Compiling module {step}");
            text.contains(filter.as_str()).then(|| {
                Label::new(text)
                    .style(TextStyle::Monospace)
                    .key(format!("step-{step}"))
            })
        });
        Column::new(lines).key("steps")
    });
    let output = Column::new([
        TextField::new(&filter)
            .placeholder("Filter")
            .key("output-filter")
            .with_label("Filter build output"),
        ScrollArea::new(lines.key("lines"))
            .key("output-scroll")
            .with_grow(1),
    ])
    .align(Align::Stretch);
    let output =
        Container::new(output.key("output-content").structural()).padding(MetricRole::GroupPadding);

    // The header's button and the toolbar's change the same state, and every
    // change is reported here.
    let controller = ToolWindowController::new();
    let maximized = ui.signal(false);
    let reported = maximized.clone();
    let layout = ToolWindowLayout::new(padded(
        "maximize-editor",
        [label("maximize-work", "The editor, where the work is.")],
    ))
    .window(
        ToolWindow::new("output", "Build output", output.key("output-body"))
            .icon(Icon::Info)
            .edge(ToolEdge::Bottom)
            .extent(Length::from(130))
            .expanded(true)
            // The button is there because of this line.
            .maximizable(true),
    )
    .window(
        ToolWindow::new(
            "maximize-notes",
            "Notes",
            padded(
                "maximize-notes-body",
                [label("maximize-note", "No arrows here.")],
            ),
        )
        .icon(Icon::Edit)
        .edge(ToolEdge::Right)
        .extent(Length::from(180))
        .expanded(true),
    )
    .controller(&controller)
    .on_change(move |_, change| match change.key.as_str() {
        "output" => reported.set(change.maximized),
        _ => Ok(()),
    });

    let command = maximized.read_only().map(|on| {
        let verb = if *on { "Restore" } else { "Maximize" };
        format!("{verb} build output")
    })?;
    let state = maximized.read_only().map(|on| {
        let state = if *on {
            "Build output fills the layout. The rest is hidden and does no work."
        } else {
            "Build output is in its place."
        };
        state.to_owned()
    })?;
    let toolbar = Row::new([
        Button::new(command, move |_| {
            let maximized = controller.is_maximized("output")?;
            controller.set_maximized("output", !maximized).map(|_| ())
        })
        .key("maximize-command"),
        Label::new(state)
            .style(TextStyle::Caption)
            .key("maximize-state"),
    ])
    .align(Align::Center);
    let window = Column::new([
        Container::new(toolbar.key("toolbar"))
            .padding(MetricRole::GroupPadding)
            .key("toolbar-area"),
        layout.key("maximize-layout").with_grow(1),
    ]);
    Ok(Container::new(window.key("window").structural())
        .preferred_size(Size::from([0, 380]))
        .border_role(ColorRole::PanelBorder)
        .key("maximize-stage"))
}

/// A layout whose tool window holds a second layout around an editor.
fn nested_example(ui: &Runtime, can_detach: bool) -> Result<ToolWindowLayout, RuntimeError> {
    let inner_text = ui.signal(
        TextDocument::new("fn inner() {\n    outline();\n}")
            .map_err(pert_ui::ApplicationError::new)?,
    );
    let inner = ToolWindowLayout::new(
        Document::edit(inner_text)
            .line_numbers(true)
            .highlight_caret_line(true)
            .key("inner-editor")
            .with_label("Inner editor"),
    )
    .center_min_width(Length::from(120))
    .detachable(can_detach)
    .window(
        ToolWindow::new(
            "nested-outline",
            "Outline",
            padded(
                "nested-outline-body",
                [Button::new("fn inner", |_| Ok(()))
                    .frameless()
                    .key("outline-item")],
            ),
        )
        .icon(Icon::Link),
    );
    Ok(ToolWindowLayout::new(padded(
        "outer-editor",
        [CodeView::new(
            ui.signal("mod structure;\n\nfn outer() {}".to_owned())
                .read_only(),
        )
        .key("outer-text")],
    ))
    .window(
        ToolWindow::new("structure", "Structure", inner.key("inner-frame"))
            .icon(Icon::Settings)
            .edge(ToolEdge::Right)
            .extent(Length::from(360)),
    )
    .detachable(can_detach))
}

pub(crate) fn tool_windows(ui: &Runtime, can_detach: bool) -> Result<Element, RuntimeError> {
    let names = ui.signal(false);
    let changes = ui.signal("No change yet.".to_owned());
    let selected = ui.signal("README.md".to_owned());
    let log = ui.signal(vec!["Workspace opened".to_owned()]);
    let controller = ToolWindowController::new();
    let mut allowed = Allowed::new(ui)?;

    // Files: a tree whose selected file the editor and the other tools follow.
    let selection = ListSelection::new(ui, SelectionMode::Single);
    let paths = ["src", "docs"]
        .into_iter()
        .chain(FILES.iter().map(|file| file.path))
        .collect::<Vec<_>>();
    let hierarchy = DataSource::new(paths)
        .search_text(|path| name(path).to_owned())
        .tree_rows(
            |path| (*path).to_owned(),
            |path| path.rsplit_once('/').map(|(folder, _)| folder.to_owned()),
            |path| Label::new(name(path)),
        )
        .map_err(pert_ui::ApplicationError::new)?;
    let tree = TreeController::new(ui, selection.clone(), hierarchy)?;
    tree.set_expanded("src", true)?;
    selection.select(["README.md".to_owned()])?;
    let (chosen, opened) = (selected.clone(), log.clone());
    let open = move |path: &str| {
        if chosen.get()? != path {
            opened.update(|lines| lines.push(format!("Opened {path}")))?;
            chosen.set(path.to_owned())?;
        }
        Ok(())
    };
    let open_chosen = open.clone();
    let files = Tree::new(&tree, 26.0)?.on_selection_change(move |_, change| {
        match change.active.as_deref().filter(|key| key.contains('.')) {
            Some(path) => open_chosen(path),
            None => Ok(()),
        }
    });

    // Search: results that select their file in the tree.
    let results = FILES.iter().filter(|file| file.path.contains("layout"));
    let results = results.enumerate().map(|(index, file)| {
        let (tree, selection, open) = (tree.clone(), selection.clone(), open.clone());
        Button::new(file.path, move |_| {
            tree.set_expanded(file.path.split('/').next().unwrap_or_default(), true)?;
            selection.select([file.path.to_owned()])?;
            open(file.path)
        })
        .frameless()
        .key(format!("result-{index}"))
    });
    let search =
        Column::new([label("search-summary", "2 files match “layout”")]).extend_children(results);

    // Problems: its title counts what it lists for the selected file.
    let problems_title = selected
        .read_only()
        .map(|path| format!("Problems ({})", problems(path).len()))?;
    let problem_list = Dynamic::new(selected.read_only(), |_, path| {
        let found = problems(path);
        let lines: Vec<_> = if found.is_empty() {
            vec![label("none", format!("Nothing found in {}.", name(path)))]
        } else {
            found
                .iter()
                .enumerate()
                .map(|(index, problem)| label(&format!("problem-{index}"), *problem))
                .collect()
        };
        Column::new(lines).key("problems")
    });
    let (checked, checked_file) = (log.clone(), selected.clone());
    let check_again = Button::icon(Icon::Refresh, "Check again", move |_| {
        let line = format!("Checked {}", checked_file.get()?);
        checked.update(|lines| lines.push(line))
    });

    // Log: what happened in the workspace, cleared from its header.
    let log_lines = Dynamic::new(log.read_only(), |_, lines| {
        let lines = lines.iter().enumerate();
        Column::new(lines.map(|(index, line)| label(&format!("log-entry-{index}"), line.as_str())))
            .key("lines")
    });
    let cleared = log.clone();
    let clear_log = Button::icon(Icon::Delete, "Clear the log", move |_| {
        cleared.set(Vec::new())
    });

    // Properties: a form over the selected file.
    let field = |pick: fn(&str) -> String| selected.read_only().map(move |path| pick(path));
    let properties = PropertyGrid::new([
        Property::new(
            "name",
            "Name",
            label("property-name", field(|path| name(path).to_owned())?),
        ),
        Property::new(
            "kind",
            "Kind",
            label("property-kind", field(|path| file(path).kind.to_owned())?),
        ),
        Property::new(
            "lines",
            "Lines",
            label("property-lines", field(|path| file(path).lines.to_owned())?),
        ),
        Property::new(
            "read-only",
            "Read only",
            Checkbox::new(ui.signal(false), "Protect the file").key("property-read-only"),
        ),
    ]);

    // The editor: the selected file, and the application's own command whose
    // label tracks Properties through `expanded_binding`.
    let show_properties = controller.clone();
    let properties_label = controller.expanded_binding(ui, "properties")?.map(|open| {
        if *open {
            "Hide Properties".to_owned()
        } else {
            "Show Properties".to_owned()
        }
    })?;
    let editor = padded(
        "editor",
        [
            Label::new(selected.read_only())
                .style(TextStyle::Caption)
                .key("editor-file"),
            CodeView::new(
                selected
                    .read_only()
                    .map(|path| file(path).text.to_owned())?,
            )
            .key("editor-text"),
            Button::new(properties_label, move |_| {
                show_properties.toggle("properties").map(|_| ())
            })
            .key("toggle-properties"),
        ],
    );

    let stripe_status = selected.read_only().map(|path| {
        let count = problems(path).len();
        let noun = if count == 1 { "problem" } else { "problems" };
        format!("{} · {count} {noun}", name(path))
    })?;
    let bottom_status = Row::new([Label::new(stripe_status)
        .style(TextStyle::Caption)
        .key("stripe-status")])
    .align(Align::Center)
    .key("bottom-status");

    let writer = changes.clone();
    let layout = ToolWindowLayout::new(editor)
        // Reserve room for the editor so opposing tool panels yield before
        // crushing it, and place a live file status readout in the bottom stripe.
        .center_min_width(Length::from(180))
        .center_min_height(Length::from(160))
        .group_split(ToolEdge::Bottom, NormalizedValue::try_from(0.6)?)
        .bottom_stripe_content(bottom_status)
        // The right edge has panels and no stripe: only the editor's button,
        // through the controller, opens Properties.
        .edge(ToolEdge::Right, EdgeMode::Panels)
        .window(
            ToolWindow::new(
                "files",
                "Files",
                files.key("files-body").with_label("Files"),
            )
            .icon(Icon::Folder)
            .extent(Length::from(200))
            .expanded(true),
        )
        .window(
            ToolWindow::new(
                "search",
                "Search",
                padded("search-body", [search.key("results")]),
            )
            .icon(Icon::Search),
        )
        .window(
            ToolWindow::new(
                "problems",
                problems_title,
                ScrollArea::new(padded("problems-lines", [problem_list.key("list")]))
                    .key("problems-body"),
            )
            .icon(Icon::Warning)
            .edge(ToolEdge::Top)
            .extent(Length::from(100))
            .actions(check_again.key("check-again")),
        )
        .window(
            ToolWindow::new(
                "log",
                "Log",
                ScrollArea::new(padded("log-lines", [log_lines.key("list")])).key("log-body"),
            )
            .icon(Icon::Info)
            .edge(ToolEdge::Bottom)
            .maximizable(allowed.permission(ui, "Maximize"))
            .actions(clear_log.key("clear-log")),
        )
        .window(
            ToolWindow::new(
                "notes",
                "Notes",
                padded(
                    "notes-body",
                    [label(
                        "notes-text",
                        "An overlay covers the editor and hides when focus leaves it.",
                    )],
                ),
            )
            .icon(Icon::Edit)
            .edge(ToolEdge::Bottom)
            .group(StripeGroup::End)
            .extent(Length::from(110))
            .overlay(true),
        )
        .window(
            ToolWindow::new(
                "properties",
                "Properties",
                Container::new(properties.key("grid"))
                    .padding(MetricRole::GroupPadding)
                    .key("properties-body"),
            )
            .icon(Icon::Tune)
            .edge(ToolEdge::Right)
            .extent(Length::from(260)),
        )
        // Permissions restrict the user, never the controller. A layout that
        // is always fixed calls `locked()` instead.
        .toggles(allowed.permission(ui, "Toggle"))
        .resizable(allowed.permission(ui, "Resize"))
        .movable(allowed.permission(ui, "Move"))
        .reorderable(allowed.permission(ui, "Reorder"))
        .draggable(allowed.permission(ui, "Drag buttons"))
        .overlayable(allowed.permission(ui, "Overlay"))
        .floatable(allowed.permission(ui, "Float"))
        .detachable(if can_detach {
            allowed.permission(ui, "Own window")
        } else {
            Permission::from(false)
        })
        .bind_show_names(names.clone())
        .controller(&controller)
        .on_change(move |_, change| writer.set(sentence(change)));

    let options = Column::new([
        Wrap::new([switch("Show names", &names), allowed.lock]).key("display"),
        Label::new("The user may")
            .style(TextStyle::Caption)
            .key("options-title"),
        Wrap::new(allowed.switches).key("permissions"),
    ])
    .key("options");
    let stage = Container::new(layout.key("frame"))
        .preferred_size(Size::from([0, 400]))
        .border_role(ColorRole::PanelBorder)
        .key("tool-stage");

    let nested = nested_example(ui, can_detach)?;
    Ok(wide_page([
        section(
            "tool-window-demo",
            "A workspace",
            [
                intro("help", HELP),
                Beside::new(options, 150.0, stage, 480.0)
                    .detail_first()
                    .key("workspace"),
                label("last-change", changes.read_only()),
            ],
        ),
        section(
            "maximize-demo",
            "Maximize a tool window",
            [
                intro("maximize-help", MAXIMIZE_HELP),
                // A weighted track gives the stage its card's width.
                Grid::new([Track::weighted(1.0)?], [maximize_example(ui)?])?
                    .key("maximize-width")
                    .structural(),
                intro("maximize-try", MAXIMIZE_TRY),
            ],
        ),
        section(
            "nested-demo",
            "Nested layouts",
            [
                intro("nested-help", NESTED_HELP),
                // A weighted track gives the stage its card's width.
                Grid::new(
                    [Track::weighted(1.0)?],
                    [Container::new(nested.key("nested"))
                        .preferred_size(Size::from([0, 240]))
                        .border_role(ColorRole::PanelBorder)
                        .key("nested-stage")],
                )?
                .key("nested-width")
                .structural(),
            ],
        ),
    ]))
}
