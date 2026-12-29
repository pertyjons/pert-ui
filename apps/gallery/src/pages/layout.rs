//! The Layout category: containers, splits, regions, scrolling, view
//! transforms and retained state.
mod composition;
pub(super) mod guides;
mod manipulation;
mod navigation;
pub(crate) use manipulation::manipulation;
mod sections;
mod tool_windows;
mod transforms;
use crate::gallery::{
    action, counter, counter_of, intro, label, page, section, stage, tile, toggle,
};
use crate::samples::{Pulse, ReceiptReadout};
pub(crate) use navigation::{NavigationTargets, describe_outcome, navigation};
use pert_ui::commands::*;
use pert_ui::prelude::*;
use pert_ui::windowing::*;
pub(crate) use sections::sections;
use std::{cell::RefCell, num::NonZeroU16, rc::Rc};
pub(crate) use tool_windows::tool_windows;
pub(crate) use transforms::transforms;
#[cfg(feature = "native")]
pub(crate) use transforms::zoom_benchmark;

pub(crate) fn layout(ui: &Runtime, status: &Signal<String>) -> Result<Element, RuntimeError> {
    let marked = ui.signal(false);
    Ok(page([
        crate::pages::bench::flow(ui)?,
        section(
            "linear",
            "Row and Column",
            [
                intro(
                    "help",
                    "Row stays on one line. Column stacks children. Both use the same standard spacing.",
                ),
                Element::new(
                    "row",
                    Row::new([tile("a", "Row A"), tile("b", "Row B"), tile("c", "Row C")]),
                ),
                Element::new(
                    "column",
                    Column::new([tile("a", "Column A"), tile("b", "Column B")]),
                ),
            ],
        ),
        flex()?,
        section(
            "wrap",
            "Wrap",
            [
                intro(
                    "help",
                    "Narrow the window: buttons move to the next line and keep their identities.",
                ),
                Element::new(
                    "flow",
                    Wrap::new(
                        [
                            ("wizball", "Wizball"),
                            ("lemmings", "Lemmings"),
                            ("paradroid", "Paradroid"),
                            ("pinball-dreams", "Pinball Dreams"),
                            ("impossible-mission", "Impossible Mission"),
                            ("lotus", "Lotus Turbo Challenge 2"),
                            ("giana", "The Great Giana Sisters"),
                            ("speedball", "Speedball 2"),
                            ("summer-games", "Summer Games"),
                            ("another-world", "Another World"),
                            ("elite", "Elite"),
                            ("bubble-bobble", "Bubble Bobble"),
                        ]
                        .into_iter()
                        .map(|(key, game)| action(key, game, status)),
                    ),
                ),
            ],
        ),
        section(
            "grid",
            "Grid: content, fixed and weighted columns",
            [
                intro(
                    "help",
                    "The first column follows content, the second prefers 120 pixels, and the last receives spare width.",
                ),
                Element::new(
                    "tracks",
                    Grid::new(
                        [
                            Track::CONTENT,
                            Track::fixed(120.into()),
                            Track::weighted(1.0)?,
                        ],
                        [
                            tile("a", "Name"),
                            tile("b", "Fixed"),
                            tile("c", "Flexible"),
                            tile("d", "Paula"),
                            tile("e", "120 px"),
                            tile("f", "Four audio channels play the soundtrack."),
                            tile("g", "Denise"),
                            tile("h", "120 px"),
                            tile("i", "Sprites and bitplanes draw the scene."),
                        ],
                    )?,
                ),
            ],
        ),
        equal_columns()?,
        section(
            "containers",
            "Container and Group",
            [
                intro(
                    "help",
                    "Transparent by default; this example adds a fill, padding and explicit size limits.",
                ),
                Element::new(
                    "box",
                    Container::new(Element::new(
                        "body",
                        Label::new("Padded and constrained")
                            .color_role(ColorRole::OnPrimaryContainer),
                    ))
                    .padding(Length::from(16))
                    .background_role(ColorRole::PrimaryContainer)
                    .limits(Size::from([200, 64]), Some(Size::from([320, 120])))?,
                ),
                Element::new(
                    "untitled",
                    Group::new(label(
                        "body",
                        "A group without a heading uses the same spacing.",
                    )),
                ),
                toggle("mark-box", "Mark the box below", &marked),
                Element::new(
                    "bound-box",
                    Container::new(label("body", "Its fill follows a binding"))
                        .padding(Length::from(12))
                        .background_role_signal(marked.map(|on| {
                            if *on {
                                ColorRole::PrimaryContainer
                            } else {
                                ColorRole::SurfaceContainer
                            }
                        })?),
                ),
            ],
        ),
    ]))
}

/// Two grids of four equal columns, one with single cells and one with
/// cells that span two columns, sharing their column lines.
fn equal_columns() -> Result<Element, RuntimeError> {
    const FOUR: NonZeroU16 = NonZeroU16::new(4).unwrap();
    const TWO: NonZeroU16 = NonZeroU16::new(2).unwrap();
    let cell = Length::from(72);
    Ok(section(
        "equal-grid",
        "Grid: equal columns and spans",
        [
            intro(
                "help",
                "Both grids have four columns of one shared width. The wide cells take two columns each and start where the first and third small cells start.",
            ),
            Element::new(
                "singles",
                Grid::equal(
                    FOUR,
                    cell,
                    [
                        tile("cell-attack", "Attack"),
                        tile("cell-decay", "Decay"),
                        tile("cell-sustain", "Sustain"),
                        tile("cell-release", "Release"),
                    ],
                )?,
            ),
            Element::new(
                "spans",
                Grid::equal(
                    FOUR,
                    cell,
                    [
                        tile("span-shape", "Shape, two columns").with_column_span(TWO),
                        tile("span-mode", "Mode, two columns").with_column_span(TWO),
                    ],
                )?,
            ),
        ],
    ))
}

/// Growth, a spacer, justification and cross-axis stretching in rows and a
/// column.
fn flex() -> Result<Element, RuntimeError> {
    Ok(section(
        "flex",
        "Growth and alignment",
        [
            intro(
                "help",
                "The middle tile grows into the spare width and the spacer pushes Help to the end. In a narrow window the growing tile gives up width and wraps, and Help stays at the end. Below, Justify::SpaceBetween spreads fixed tiles, Align::Stretch fills a row's height, and a column grows its body into the stage.",
            ),
            stage(
                "grow-row",
                88,
                Row::new([
                    tile("name", "Name"),
                    tile("grows", "Grows into the spare width").with_grow(1),
                    Element::spacer("gap"),
                    tile("help", "Help"),
                ])
                .key("row"),
            ),
            stage(
                "spread-row",
                56,
                Row::new([tile("a", "Start"), tile("b", "Middle"), tile("c", "End")])
                    .justify(Justify::SpaceBetween)
                    .key("row"),
            ),
            stage(
                "stretch-row",
                96,
                Row::new([
                    tile("short", "Stretched"),
                    tile("tall", "Every tile fills the row's height"),
                ])
                .align(Align::Stretch)
                .key("row"),
            ),
            stage(
                "grow-column",
                160,
                Column::new([
                    tile("header", "Header"),
                    tile("body", "The body grows into the stage's height").with_grow(1),
                    tile("footer", "Footer"),
                ])
                .key("column"),
            ),
        ],
    ))
}
const CONTENT_SPLIT_HELP: &str = "Content rules follow the label until a drag commits a fixed extent; cancelling restores the previous rule.";
pub(crate) fn splits(ui: &Runtime) -> Result<Element, RuntimeError> {
    let outer = ui.signal(true);
    let inner = ui.signal(true);
    let content = ui.signal("Short content".to_owned());
    let content_writer = content.clone();
    let mut examples = vec![
        intro(
            "help",
            "Drag a divider or focus it with Tab and use arrows (Shift: larger steps). Release commits; Escape cancels. Locks preserve sizing preferences.",
        ),
        toggle("outer-lock", "The outer divider can be dragged", &outer),
        toggle("inner-lock", "The inner divider can be dragged", &inner),
        stage(
            "nested-stage",
            380,
            Element::new(
                "outer-split",
                SplitPane::new(
                    SplitAxis::TopBottom,
                    Element::new(
                        "middle-split",
                        SplitPane::new(
                            SplitAxis::LeftRight,
                            tile("editor", "Ratio 60% / 40% — independently resizable"),
                            Element::new(
                                "locked-split",
                                SplitPane::new(
                                    SplitAxis::TopBottom,
                                    tile("details", "Locked first extent: 100 px"),
                                    tile("preview", "Preview fills the rest"),
                                )
                                .sizing(SplitSizing::first(100.into()))
                                .locked(),
                            ),
                        )
                        .sizing(SplitSizing::ratio(0.6)?)
                        .resizable(inner.read_only()),
                    ),
                    tile("log", "Outer second extent: 90 px"),
                )
                .sizing(SplitSizing::second(90.into()))
                .resizable(outer.read_only()),
            ),
        ),
        intro(
            "rules-help",
            "Sizing rules below are separate examples. Resize the window, drag, then cancel with Escape to compare them.",
        ),
    ];
    for (key, title, rule) in [
        ("equal", "Equal shares (default)", SplitSizing::EQUAL),
        (
            "first",
            "Fixed first extent: 180 px",
            SplitSizing::first(180.into()),
        ),
        (
            "second",
            "Fixed second extent: 180 px",
            SplitSizing::second(180.into()),
        ),
        ("ratio", "Locked ratio: 30% / 70%", SplitSizing::ratio(0.3)?),
    ] {
        let split = SplitPane::new(
            SplitAxis::LeftRight,
            tile("a", title),
            tile("b", "Second pane"),
        )
        .sizing(rule);
        let split = if key == "ratio" {
            split.locked()
        } else {
            split
        };
        examples.push(stage(key, 120, Element::new("split", split)));
    }
    examples.push(Element::new(
        "change-content",
        Button::new("Toggle content width", move |_| {
            let next = if content_writer.get()? == "Short content" {
                "Longer content changes the preferred edge width"
            } else {
                "Short content"
            };
            content_writer.set(next.into())
        }),
    ));
    for (key, rule) in [
        ("content-first", SplitSizing::CONTENT_FIRST),
        ("content-second", SplitSizing::CONTENT_SECOND),
    ] {
        examples.push(label(
            &format!("{key}-title"),
            if key == "content-first" {
                "Content-sized first pane"
            } else {
                "Content-sized second pane"
            },
        ));
        examples.push(stage(
            key,
            110,
            Element::new(
                "split",
                SplitPane::new(
                    SplitAxis::LeftRight,
                    Element::new("first", Label::new(content.read_only())),
                    Element::new("second", Label::new(content.read_only())),
                )
                .sizing(rule),
            ),
        ));
    }
    examples.push(intro("content-help", CONTENT_SPLIT_HELP));
    examples.push(stage(
        "limits",
        140,
        Element::new(
            "split",
            SplitPane::new(
                SplitAxis::LeftRight,
                Element::new(
                    "first",
                    Container::new(label("text", "Width 100–180 px"))
                        .limits(Size::from([100, 60]), Some(Size::from([180, 140])))?,
                ),
                Element::new(
                    "second",
                    Container::new(label(
                        "text",
                        "Width 120–240 px; spare space remains after both maxima",
                    ))
                    .limits(Size::from([120, 60]), Some(Size::from([240, 140])))?,
                ),
            ),
        ),
    ));
    Ok(page([
        crate::pages::bench::split(ui)?,
        section(
            "splits",
            "Independent nested splits and sizing rules",
            examples,
        ),
    ]))
}
pub(crate) fn region_layouts(ui: &Runtime) -> Result<Element, RuntimeError> {
    let permissions: Vec<_> = (0..4).map(|_| ui.signal(true)).collect();
    let whole = ui.signal(true);
    let mut examples = vec![intro(
        "help",
        "Drag an edge to resize its region. All five regions are present and the center contains another RegionLayout. Each outer edge can be locked independently, and the layout-wide switch locks every edge at once: the stricter setting wins, so an edge resizes only while both allow it. Each region scrolls overflow.",
    )];
    // The layout-wide switch and the four edges side by side, in one row.
    let mut locks = vec![
        Label::new("Can be dragged:")
            .color_role(ColorRole::Muted)
            .key("locks-title"),
        toggle("lock-all", "All edges", &whole),
    ];
    for (i, (name, title)) in [
        ("top", "Top"),
        ("bottom", "Bottom"),
        ("left", "Left"),
        ("right", "Right"),
    ]
    .into_iter()
    .enumerate()
    {
        locks.push(toggle(&format!("lock-{name}"), title, &permissions[i]));
    }
    examples.push(Wrap::new(locks).gap(MetricRole::SectionGap).key("locks"));
    examples.push(stage(
        "shell-stage",
        420,
        Element::new(
            "outer-shell",
            RegionLayout::new()
                .top(tile("global-tools", "Top — full-width global tools"))
                .top_height(64.into())
                .top_resizable(permissions[0].read_only())
                .bottom(tile("global-status", "Bottom — full-width global status"))
                .bottom_height(48.into())
                .bottom_resizable(permissions[1].read_only())
                .left(tile("navigation", "Left navigation"))
                .left_width(140.into())
                .left_resizable(permissions[2].read_only())
                .right(tile("inspector", "Right inspector"))
                .right_width(160.into())
                .right_resizable(permissions[3].read_only())
                .resizable(whole.read_only())
                .center(Element::new(
                    "inner-shell",
                    RegionLayout::new()
                        .top(label(
                            "local-tools",
                            "Local toolbar (content-sized, locked by default)",
                        ))
                        .center(Element::new(
                            "local-content",
                            Group::titled("Nested center", counter(ui, "local-counter")?),
                        ))
                        .bottom(label("local-status", "Local status")),
                )),
        ),
    ));
    examples.push(stage(
        "sparse-shell",
        100,
        Element::new(
            "sparse",
            RegionLayout::new().top(tile("only", "A lone top region: no empty-slot divider")),
        ),
    ));
    Ok(page([section(
        "shells",
        "RegionLayout inside RegionLayout",
        examples,
    )]))
}
const PULSE_HELP: &str = "The highlighted cell advances while running; hide this view or choose another page to suspend it.";
pub(crate) fn state(
    ui: &Runtime,
    commands: [&CommandId; 2],
    receipt: ReadSignal<Option<PresentationReceipt>>,
    note: ReadSignal<String>,
    can_detach: bool,
) -> Result<Element, RuntimeError> {
    let shown = ui.signal(true);
    let running = ui.signal(false);
    let [detach, guarded] = commands.map(CommandId::clone);
    // The latest button invocation of either command, shown with its outcome.
    let invocation = ui.signal(None::<CommandReceipt>);
    let command_status = invocation.read_only();
    let guarded_invocation = invocation.clone();
    Ok(page([
        section(
            "tabs",
            "Nested Tabs with independent state",
            [
                intro(
                    "help",
                    "Each tab has its own counter. Switch and return. Arrow keys select focused tabs; Ctrl+Tab switches from their content. Narrow titles scroll with arrows or the wheel. Drag a title along the strip, or press Alt with Left or Right, to reorder. In the desktop app you can also drag a detachable tab off the strip to open a window.",
                ),
                stage("tabs-stage", 200, nested_tabs(ui, can_detach)?),
            ],
        ),
        section(
            "visibility",
            "Retained View visibility",
            [
                intro(
                    "help",
                    "Increment, hide, then show: the count is retained. Start updates and hide this view or choose another page to suspend them.",
                ),
                toggle("show-view", "Show the view", &shown),
                toggle("run-pulse", "Run the updates", &running),
                Element::new(
                    "retained-view",
                    View::new(Element::new(
                        "content",
                        Column::new([
                            counter(ui, "retained-counter")?,
                            intro("pulse-help", PULSE_HELP),
                            Element::new("pulse", Pulse::new(running.read_only())),
                        ]),
                    ))
                    .visible_signal(shown.read_only()),
                ),
            ],
        ),
        section(
            "detach-view",
            "Detach a single view",
            [
                intro(
                    "detach-help",
                    if can_detach {
                        "The first view moves to a window of its own, and its counter keeps counting there. Any mounted view can, not only a tab; closing the window docks it again. The second View sets Element::with_detachable(false), so the identical request is refused."
                    } else {
                        "Detaching views into separate OS windows is unavailable in this host. Tab reordering and in-view Floating windows remain active."
                    },
                ),
                Wrap::new([
                    Element::new(
                        "detach-action",
                        Button::new("Open this view in a window (Primary+D)", move |cx| {
                            let receipt = cx.invoke_command(
                                &detach,
                                cx.command_context(CommandSource::Button),
                            )?;
                            invocation.set(Some(receipt))
                        })
                        .enabled(can_detach),
                    ),
                    Element::new(
                        "guarded-action",
                        Button::new("Try the protected view", move |cx| {
                            let receipt = cx.invoke_command(
                                &guarded,
                                cx.command_context(CommandSource::Button),
                            )?;
                            guarded_invocation.set(Some(receipt))
                        })
                        .enabled(can_detach),
                    ),
                ])
                .gap(MetricRole::ItemGap)
                .key("window-actions"),
                Wrap::new([
                    Element::new(
                        "detach-status",
                        ReceiptReadout::new(
                            receipt,
                            PresentationReceipt::status_binding,
                            |status| format!("Window operation: {status:?}"),
                            note,
                        ),
                    ),
                    Element::new(
                        "command-status",
                        ReceiptReadout::new(
                            command_status,
                            CommandReceipt::status_binding,
                            |status| match status {
                                CommandStatus::Pending => "Button command: pending".to_owned(),
                                CommandStatus::Finished(Ok(_)) => "Button command: done".to_owned(),
                                CommandStatus::Finished(Err(error)) => {
                                    format!("Button command failed: {error}")
                                }
                                CommandStatus::Cancelled => "Button command: cancelled".to_owned(),
                            },
                            "No button command invoked yet.",
                        ),
                    ),
                ])
                .gap(MetricRole::SectionGap)
                .key("window-outcome"),
                Element::new(
                    "detachable-view",
                    View::new(Element::new(
                        "detachable-content",
                        Group::titled("Retained view", counter(ui, "detachable-counter")?),
                    )),
                ),
                Element::new(
                    "guarded-view",
                    View::new(Element::new(
                        "guarded-content",
                        Group::titled(
                            "Protected view",
                            label("guarded-text", "This view never leaves the window."),
                        ),
                    )),
                )
                .with_detachable(false),
            ],
        ),
    ]))
}
/// Six retained views in a strip that is both detachable and reorderable. The
/// application owns the order: a move edits it and describes the tabs again,
/// and each view keeps its key, and with it its count.
fn nested_tabs(ui: &Runtime, can_detach: bool) -> Result<Element, RuntimeError> {
    let counts: Rc<Vec<Signal<u64>>> = Rc::new((0..6).map(|_| ui.signal(0u64)).collect());
    let order = Rc::new(RefCell::new((0..6).collect::<Vec<usize>>()));
    let describe = {
        let counts = counts.clone();
        move |order: &[usize]| -> Result<Vec<Tab>, RuntimeError> {
            order
                .iter()
                .map(|&i| {
                    Ok(Tab::new(
                        format!("view-{i}"),
                        format!("Retained view {}", i + 1),
                        counter_of(counts[i].clone(), "counter")?,
                    )
                    // The last view is excluded, so one strip shows both states.
                    .detachable(can_detach && i < 5))
                })
                .collect()
        }
    };
    let tabs = describe(&order.borrow())?;
    Ok(Element::new(
        "nested-tabs",
        Tabs::new(tabs)
            .detachable(can_detach)
            .reorderable(move |cx, drop| {
                let index = |key: &str| key.strip_prefix("view-")?.parse::<usize>().ok();
                let Some(moved) = drop.items().first().and_then(|key| index(key)) else {
                    return Ok(false);
                };
                let mut order = order.borrow_mut();
                let Some(from) = order.iter().position(|&i| i == moved) else {
                    return Ok(false);
                };
                // Resolved before the removal, since the position may name the
                // moved tab itself, which leaves the order as it is.
                let place = |key: &str| index(key).and_then(|t| order.iter().position(|&i| i == t));
                let boundary = match drop.position() {
                    ListDropPosition::Before(key) => place(key),
                    ListDropPosition::After(key) => place(key).map(|position| position + 1),
                    _ => None,
                }
                .unwrap_or(order.len());
                order.remove(from);
                order.insert(boundary - usize::from(from < boundary), moved);
                let strip = cx.id();
                let tabs: Vec<Element> = describe(&order)?
                    .into_iter()
                    .map(Tab::into_element)
                    .collect();
                cx.defer(move |ui| ui.reconcile_children(&strip, tabs))?;
                Ok(true)
            }),
    ))
}
fn scroll_view(ui: &Runtime, key: &str, area: ScrollArea) -> Element {
    let offset = ui.signal(Point::ZERO);
    let guide = guides::Guide::Scroll(offset.read_only());
    let area = area.on_scroll(move |_, at, _| offset.set(at));
    guide.around(ui, area.key(key))
}

pub(crate) fn scrolling(ui: &Runtime, status: &Signal<String>) -> Result<Element, RuntimeError> {
    Ok(page([
        section(
            "vertical",
            "Vertical ScrollArea (default)",
            [
                intro(
                    "help",
                    "Shaded edges show where more content lies. Scroll with the wheel or arrow keys. Tab reveals offscreen buttons.",
                ),
                stage(
                    "vertical-stage",
                    180,
                    scroll_view(
                        ui,
                        "vertical-scroll",
                        ScrollArea::new(Element::new(
                            "items",
                            Column::new((0..30).map(|i| {
                                action(
                                    &format!("item-{i}"),
                                    format!("Vertical item {}", i + 1),
                                    status,
                                )
                            })),
                        )),
                    ),
                ),
            ],
        ),
        section(
            "horizontal",
            "Horizontal ScrollArea",
            [stage(
                "horizontal-stage",
                100,
                scroll_view(
                    ui,
                    "horizontal-scroll",
                    ScrollArea::new(Element::new(
                        "items",
                        Row::new((0..12).map(|i| {
                            tile(&format!("item-{i}"), format!("Horizontal card {}", i + 1))
                        })),
                    ))
                    .axes(ScrollAxes::Horizontal),
                ),
            )],
        ),
        section(
            "both",
            "ScrollArea on both axes",
            [stage(
                "both-stage",
                200,
                scroll_view(
                    ui,
                    "both-scroll",
                    ScrollArea::new(Element::new(
                        "grid",
                        Grid::new(
                            [Track::fixed(220.into()); 5],
                            (0..40).map(|i| {
                                Element::new(
                                    format!("cell-{i}"),
                                    Container::new(action(
                                        "action",
                                        format!("Cell {}", i + 1),
                                        status,
                                    ))
                                    .size_limits(SizeLimits::at_least(Size::from([220, 48]))),
                                )
                            }),
                        )?,
                    ))
                    .axes(ScrollAxes::Both),
                ),
            )],
        ),
        section(
            "fixed",
            "Fixed View",
            [
                intro(
                    "help",
                    "This viewport stays at local zero and clips overflow. It does not scroll; place a ScrollArea inside a fixed frame when content should scroll independently.",
                ),
                stage(
                    "fixed-stage",
                    80,
                    Element::new(
                        "fixed-view",
                        View::new(Element::new(
                            "items",
                            Column::new((0..6).map(|i| {
                                label(
                                    &format!("fixed-{i}"),
                                    format!("Fixed content line {}", i + 1),
                                )
                            })),
                        ))
                        .fixed(),
                    ),
                ),
            ],
        ),
    ]))
}
