//! Hidden and empty content takes no space and no gap, whatever holds it.
use pert_ui::{component::*, testing::Driver, *};
use std::num::NonZeroU16;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn button(key: &str) -> Element {
    Element::new(key, Button::new(key, |_| Ok(())))
}
fn runtime() -> TestResult<Runtime> {
    let ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(400.0, 300.0, 1.0)?)?;
    Ok(ui)
}
fn bounds(ui: &Runtime, key: &str) -> Option<[f32; 4]> {
    ui.inspect()
        .components
        .into_iter()
        .find(|component| component.key == key)
        .and_then(|component| component.details.box_model.border_box)
}

/// The kinds of content that show nothing while `shown` is false.
const KINDS: [&str; 6] = [
    "view",
    "show",
    "dynamic",
    "nested view",
    "row of views",
    "scroll area",
];
fn content(kind: &str, shown: &Signal<bool>) -> Element {
    let view = || View::new(button("content")).visible_signal(shown.clone());
    match kind {
        "view" => Element::new("hidden", view()),
        "show" => Element::new("hidden", Show::new(shown.clone(), |_| button("content"))),
        "dynamic" => Element::new(
            "hidden",
            Dynamic::new(shown.clone(), |_, shown| {
                Element::new("items", Column::new(shown.then(|| button("content"))))
            }),
        ),
        "nested view" => Element::new("hidden", Column::new([Element::new("inner", view())])),
        "row of views" => Element::new("hidden", Row::new([Element::new("inner", view())])),
        _ => Element::new("hidden", ScrollArea::new(Element::new("inner", view()))),
    }
}

/// The containers that put a gap between their children.
const HOSTS: [&str; 10] = [
    "column",
    "row",
    "wrap",
    "grid",
    "tracks",
    "form",
    "toolbar",
    "tool groups",
    "wrapping tools",
    "split",
];
fn host(ui: &Runtime, host: &str, children: Vec<Element>) -> TestResult<Element> {
    let gap = Length::from(8);
    Ok(match host {
        "column" => Element::new("host", Column::new(children)),
        "row" => Element::new("host", Row::new(children)),
        "wrap" => Element::new("host", Wrap::new(children)),
        "grid" => Element::new("host", Grid::equal(NonZeroU16::MIN, gap, children)?),
        "tracks" => Element::new("host", Grid::new([Track::weighted(1.0)?], children)?),
        "form" => Element::new("host", Form::new(children)),
        "toolbar" => Element::new(
            "host",
            Toolbar::new(ui, [ToolGroup::new("group", children)])?,
        ),
        "tool groups" | "wrapping tools" => {
            let groups = children
                .into_iter()
                .enumerate()
                .map(|(index, child)| ToolGroup::new(format!("group-{index}"), [child]));
            let toolbar = Toolbar::new(ui, groups)?;
            Element::new(
                "host",
                if host == "wrapping tools" {
                    toolbar.overflow(ToolbarOverflow::Wrap)
                } else {
                    toolbar
                },
            )
        }
        _ => {
            let mut children = children.into_iter();
            let (Some(first), Some(second)) = (children.next(), children.next()) else {
                return Err("a split holds two".into());
            };
            Element::new(
                "host",
                SplitPane::new(SplitAxis::TopBottom, first, second)
                    .sizing(SplitSizing::CONTENT_FIRST),
            )
        }
    })
}

#[test]
fn hidden_content_leaves_no_gap_and_returns_with_one() -> TestResult {
    for name in HOSTS {
        // Where the content beside it goes when it is alone.
        let alone = {
            let mut ui = runtime()?;
            let children = if name == "split" {
                vec![Element::new("nothing", Column::new([])), button("after")]
            } else {
                vec![button("after")]
            };
            let root = host(&ui, name, children)?;
            ui.mount_tree(root)?;
            Driver::new(&mut ui).settle()?;
            bounds(&ui, "after")
        };
        for kind in KINDS {
            if kind == "scroll area"
                && matches!(
                    name,
                    "row" | "wrap" | "toolbar" | "tool groups" | "wrapping tools"
                )
            {
                continue; // It fills the offered width there.
            }
            let mut ui = runtime()?;
            let shown = ui.signal(false);
            let root = host(&ui, name, vec![content(kind, &shown), button("after")])?;
            ui.mount_tree(root)?;
            Driver::new(&mut ui).settle()?;
            assert_eq!(bounds(&ui, "after"), alone, "{kind} in {name}");

            shown.set(true)?;
            Driver::new(&mut ui).settle()?;
            assert_ne!(bounds(&ui, "after"), alone, "{kind} in {name}, shown");
            shown.set(false)?;
            Driver::new(&mut ui).settle()?;
            assert_eq!(
                bounds(&ui, "after"),
                alone,
                "{kind} in {name}, hidden again"
            );
        }
    }
    Ok(())
}

#[test]
fn hidden_content_between_two_children_leaves_one_gap() -> TestResult {
    for (name, gap_axis) in [
        ("column", 1),
        ("row", 0),
        ("wrap", 0),
        ("grid", 1),
        ("form", 1),
    ] {
        let mut ui = runtime()?;
        let shown = ui.signal(false);
        let root = host(
            &ui,
            name,
            vec![button("before"), content("view", &shown), button("after")],
        )?;
        ui.mount_tree(root)?;
        Driver::new(&mut ui).settle()?;
        let (before, after) = (
            bounds(&ui, "before").ok_or("before")?,
            bounds(&ui, "after").ok_or("after")?,
        );
        let gap = after[gap_axis] - (before[gap_axis] + before[gap_axis + 2]);
        assert!((gap - 8.0).abs() < 0.01, "{name}: {gap}");
    }
    Ok(())
}

#[test]
fn a_spacer_and_an_empty_visible_box_keep_their_place() -> TestResult {
    let mut ui = runtime()?;
    ui.mount_tree(Element::new(
        "host",
        Row::new([button("start"), Element::spacer("space"), button("end")]),
    ))?;
    Driver::new(&mut ui).settle()?;
    let end = bounds(&ui, "end").ok_or("end")?;
    assert!((end[0] + end[2] - 400.0).abs() < 0.01, "{end:?}");

    let mut ui = runtime()?;
    ui.mount_tree(Element::new(
        "host",
        Column::new([Element::new("empty", Container::default()), button("after")]),
    ))?;
    Driver::new(&mut ui).settle()?;
    assert_eq!(bounds(&ui, "after").ok_or("after")?[1], 8.0);
    Ok(())
}

/// An edge of a region layout and its place in the center's rectangle.
const EDGES: [&str; 4] = ["top", "bottom", "left", "right"];
fn regions(edge: &str, content: Element, extent: Option<f32>) -> TestResult<RegionLayout> {
    let layout = RegionLayout::new().center(button("middle"));
    let layout = match edge {
        "top" => layout.top(content),
        "bottom" => layout.bottom(content),
        "left" => layout.left(content),
        _ => layout.right(content),
    };
    let Some(extent) = extent else {
        return Ok(layout);
    };
    let extent = Length::new(extent)?;
    Ok(match edge {
        "top" => layout.top_height(extent),
        "bottom" => layout.bottom_height(extent),
        "left" => layout.left_width(extent),
        _ => layout.right_width(extent),
    })
}

#[test]
fn a_hidden_region_takes_no_space_and_gets_its_extent_back() -> TestResult {
    for edge in EDGES {
        for extent in [None, Some(80.0)] {
            for kind in KINDS {
                let mut ui = runtime()?;
                let shown = ui.signal(false);
                ui.mount_tree(Element::new(
                    "regions",
                    regions(edge, content(kind, &shown), extent)?,
                ))?;
                Driver::new(&mut ui).settle()?;
                let case = format!("{kind} at the {edge}, {extent:?}");
                // Content that is empty rather than hidden keeps an extent
                // the application gave its region.
                let empty = kind == "dynamic" && extent.is_some();
                let whole = Some([0.0, 0.0, 400.0, 300.0]);
                assert_eq!(bounds(&ui, "center") == whole, !empty, "{case}");

                shown.set(true)?;
                Driver::new(&mut ui).settle()?;
                let center = bounds(&ui, "center").ok_or("center")?;
                assert_ne!(Some(center), whole, "{case}, shown");
                if extent.is_some() {
                    let left = match edge {
                        "top" | "bottom" => 300.0 - center[3],
                        _ => 400.0 - center[2],
                    };
                    assert_eq!(left, 88.0, "{case}: 80 and a divider of 8");
                }
                shown.set(false)?;
                Driver::new(&mut ui).settle()?;
                assert_eq!(
                    bounds(&ui, "center") == whole,
                    !empty,
                    "{case}, hidden again"
                );
            }
        }
    }
    Ok(())
}

#[test]
fn a_lone_hidden_region_takes_no_space() -> TestResult {
    let mut ui = runtime()?;
    let shown = ui.signal(false);
    ui.mount_tree(Element::new(
        "column",
        Column::new([
            Element::new("regions", RegionLayout::new().top(content("view", &shown))),
            button("after"),
        ]),
    ))?;
    Driver::new(&mut ui).settle()?;
    assert_eq!(bounds(&ui, "after").ok_or("after")?[1], 0.0);
    shown.set(true)?;
    Driver::new(&mut ui).settle()?;
    assert!(bounds(&ui, "after").ok_or("after")?[1] > 8.0);
    Ok(())
}

#[test]
fn a_split_restores_a_dragged_position_and_cancels_a_drag_of_a_hidden_child() -> TestResult {
    let mut ui = runtime()?;
    let shown = ui.signal(true);
    let resized = std::rc::Rc::new(std::cell::Cell::new(0));
    let count = resized.clone();
    let split = ui.mount_tree(Element::new(
        "split",
        SplitPane::new(
            SplitAxis::LeftRight,
            content("view", &shown),
            button("after"),
        )
        .on_resize(move |_, _, _| {
            count.set(count.get() + 1);
            Ok(())
        }),
    ))?;
    Driver::new(&mut ui).settle()?;
    let divider = |ui: &Runtime| {
        let after = bounds(ui, "after").map_or(0.0, |after| after[0]);
        Point::new(after - 4.0, 150.0)
    };
    let from = divider(&ui)?;
    let to = Point::new(from.x() + 60.0, 150.0)?;
    crate::support::drag_between(&mut ui, from, to);
    Driver::new(&mut ui).settle()?;
    let dragged = bounds(&ui, "after");
    assert_eq!(resized.get(), 1);

    // Hidden in the middle of another drag, which then ends without a commit.
    let from = divider(&ui)?;
    let press = PointerKind::Press(PointerButton::Primary);
    crate::support::pointer_at(&mut ui, from, press);
    crate::support::pointer_at(
        &mut ui,
        Point::new(from.x() - 90.0, 150.0)?,
        PointerKind::Move,
    );
    shown.set(false)?;
    Driver::new(&mut ui).settle()?;
    assert_eq!(bounds(&ui, "after"), Some([0.0, 0.0, 400.0, 300.0]));
    crate::support::pointer_at(
        &mut ui,
        Point::new(from.x() - 120.0, 150.0)?,
        PointerKind::Release(PointerButton::Primary),
    );
    Driver::new(&mut ui).settle()?;
    assert_eq!(resized.get(), 1, "nothing was committed");
    // No divider is left to press or to focus.
    assert!(ui.focus(&split).is_err() || ui.bounds(&split)?.is_some());

    shown.set(true)?;
    Driver::new(&mut ui).settle()?;
    assert_eq!(bounds(&ui, "after"), dragged, "the position returned");
    Ok(())
}

#[test]
fn an_open_section_without_visible_content_leaves_no_gap() -> TestResult {
    let mut ui = runtime()?;
    let shown = ui.signal(false);
    ui.mount_tree(Element::new(
        "column",
        Column::new([
            Element::new(
                "section",
                Collapsible::new("Section", content("view", &shown)).expanded(true),
            ),
            button("after"),
        ]),
    ))?;
    Driver::new(&mut ui).settle()?;
    let open = bounds(&ui, "after").ok_or("after")?[1];
    let section = bounds(&ui, "section").ok_or("section")?;
    assert_eq!(open, section[3] + 8.0);
    shown.set(true)?;
    Driver::new(&mut ui).settle()?;
    let content = bounds(&ui, "content").ok_or("content")?;
    assert_eq!(
        bounds(&ui, "after").ok_or("after")?[1],
        open + 8.0 + content[3]
    );
    Ok(())
}

/// A component that says its content is hidden but insists on a size and takes
/// clicks.
struct Insistent;
impl Component for Insistent {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn presence(&self, _: &[Presence]) -> Presence {
        Presence::Hidden
    }
    fn measure_limits(&self, _: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        Ok(SizeLimits::at_least(Size::new(40.0, 40.0)?))
    }
}
/// Presses at `x`, `y` and reports how often `clicked` counted.
fn press(ui: &mut Runtime, x: f32, y: f32) -> TestResult {
    crate::support::click_at(ui, Point::new(x, y)?);
    Driver::new(ui).settle()?;
    Ok(())
}

#[test]
fn a_hidden_child_of_a_split_takes_no_clicks_whatever_its_minimum() -> TestResult {
    for first in [true, false] {
        let mut ui = runtime()?;
        let clicks = ui.signal(0);
        let count = clicks.clone();
        let button = Element::new(
            "after",
            Button::new("after", move |_| count.set(count.get()? + 1)),
        );
        let insistent = Element::new("hidden", Insistent);
        let (a, b) = if first {
            (insistent, button)
        } else {
            (button, insistent)
        };
        ui.mount_tree(Element::new(
            "split",
            SplitPane::new(SplitAxis::LeftRight, a, b),
        ))?;
        Driver::new(&mut ui).settle()?;
        press(&mut ui, 10.0, 10.0)?;
        assert_eq!(clicks.get()?, 1, "first: {first}");
    }
    Ok(())
}

#[test]
fn a_split_with_two_hidden_children_shows_neither() -> TestResult {
    let mut ui = runtime()?;
    let shown = ui.signal(false);
    let hidden = |key: &str| {
        Element::new(
            key,
            View::new(button("content")).visible_signal(shown.clone()),
        )
    };
    let split = SplitPane::new(SplitAxis::LeftRight, hidden("a"), hidden("b"));
    ui.mount_tree(Element::new("split", split))?;
    Driver::new(&mut ui).settle()?;
    for key in ["a", "b"] {
        assert_eq!(
            bounds(&ui, key).map(|bounds| bounds[2] * bounds[3]),
            Some(0.0),
            "{key}"
        );
    }
    shown.set(true)?;
    Driver::new(&mut ui).settle()?;
    assert!(bounds(&ui, "b").is_some_and(|bounds| bounds[0] > 100.0));
    Ok(())
}

#[test]
fn emptying_a_content_sized_pane_during_a_resize_cancels_it() -> TestResult {
    let mut ui = runtime()?;
    let shown = ui.signal(true);
    let resized = std::rc::Rc::new(std::cell::Cell::new(0));
    let count = resized.clone();
    ui.mount_tree(Element::new(
        "split",
        SplitPane::new(
            SplitAxis::LeftRight,
            content("dynamic", &shown),
            button("after"),
        )
        .sizing(SplitSizing::CONTENT_FIRST)
        .on_resize(move |_, _, _| {
            count.set(count.get() + 1);
            Ok(())
        }),
    ))?;
    Driver::new(&mut ui).settle()?;
    let before = bounds(&ui, "after");
    let from = Point::new(before.map_or(0.0, |after| after[0]) - 4.0, 150.0)?;
    let press = PointerKind::Press(PointerButton::Primary);
    crate::support::pointer_at(&mut ui, from, press);
    let to = Point::new(from.x() + 60.0, 150.0)?;
    crate::support::pointer_at(&mut ui, to, PointerKind::Move);
    Driver::new(&mut ui).settle()?;
    assert_ne!(bounds(&ui, "after"), before, "the drag moves the divider");
    shown.set(false)?;
    Driver::new(&mut ui).settle()?;
    assert_eq!(bounds(&ui, "after"), Some([0.0, 0.0, 400.0, 300.0]));
    let release = PointerKind::Release(PointerButton::Primary);
    crate::support::pointer_at(&mut ui, to, release);
    Driver::new(&mut ui).settle()?;
    assert_eq!(resized.get(), 0);
    shown.set(true)?;
    Driver::new(&mut ui).settle()?;
    assert_eq!(bounds(&ui, "after"), before, "still sized by its content");
    Ok(())
}

#[test]
fn an_empty_container_of_containers_leaves_no_gap() -> TestResult {
    let kinds: [fn(&Runtime) -> TestResult<Element>; 4] = [
        |_| Ok(Element::new("empty", Form::new([]))),
        |_| {
            let column = [Track::weighted(1.0)?];
            Ok(Element::new("empty", Grid::new(column, [])?))
        },
        |_| Ok(Element::new("empty", RegionLayout::new())),
        |ui| {
            let shown = ui.signal(false);
            let hidden = View::new(button("content")).visible_signal(shown);
            Ok(Element::new(
                "empty",
                Form::new([Element::new("hidden", hidden)]),
            ))
        },
    ];
    for (index, kind) in kinds.into_iter().enumerate() {
        let mut ui = runtime()?;
        let children = [button("before"), kind(&ui)?, button("after")];
        ui.mount_tree(Element::new("host", Column::new(children)))?;
        Driver::new(&mut ui).settle()?;
        let before = bounds(&ui, "before").ok_or("before")?;
        let after = bounds(&ui, "after").ok_or("after")?;
        let gap = after[1] - before[1] - before[3];
        assert!(gap > 0.0 && gap < 20.0, "{index}: {gap}");
        let alone = {
            let mut ui = runtime()?;
            let children = [button("before"), button("after")];
            ui.mount_tree(Element::new("host", Column::new(children)))?;
            Driver::new(&mut ui).settle()?;
            bounds(&ui, "after")
        };
        assert_eq!(Some(after), alone, "{index}");
        assert_eq!(bounds(&ui, "empty").map(|empty| empty[3]), Some(0.0));
    }
    Ok(())
}

#[test]
fn a_shown_but_empty_child_keeps_a_fixed_region() -> TestResult {
    let mut ui = runtime()?;
    let shown = ui.signal(true);
    let side = Show::new(shown.clone(), |_| Element::new("items", Column::new([])));
    let layout = regions("left", Element::new("side", side), Some(80.0))?;
    ui.mount_tree(Element::new("host", layout))?;
    Driver::new(&mut ui).settle()?;
    let center = |ui: &Runtime| bounds(ui, "center").map(|center| center[0]);
    assert!(center(&ui) >= Some(80.0), "{:?}", center(&ui));
    shown.set(false)?;
    Driver::new(&mut ui).settle()?;
    assert_eq!(center(&ui), Some(0.0));
    Ok(())
}

/// Every mounted component with `key` that is visible.
fn visible(ui: &Runtime, key: &str) -> bool {
    ui.inspect()
        .components
        .iter()
        .any(|component| component.key == key && component.visible)
}

#[test]
fn a_toolbar_group_with_nothing_to_show_keeps_no_separator_and_is_not_moved() -> TestResult {
    let mut ui = runtime()?;
    let shown = ui.signal(false);
    let toolbar = Toolbar::new(
        &ui,
        [
            ToolGroup::new("first", [content("view", &shown)]),
            ToolGroup::separator("line"),
            ToolGroup::new("second", [button("after")]).essential(),
        ],
    )?;
    ui.mount_tree(Element::new("host", toolbar))?;
    Driver::new(&mut ui).settle()?;
    assert!(!visible(&ui, "line"));
    let alone = bounds(&ui, "after");
    shown.set(true)?;
    Driver::new(&mut ui).settle()?;
    assert!(visible(&ui, "line"));
    assert_ne!(bounds(&ui, "after"), alone);

    // Too narrow for both: only a group with something to show moves away.
    let collapsed = |ui: &Runtime| {
        ui.inspect()
            .components
            .into_iter()
            .find_map(|component| component.details.properties.get("collapsed_keys").cloned())
    };
    ui.set_viewport(Viewport::new(100.0, 300.0, 1.0)?)?;
    Driver::new(&mut ui).settle()?;
    assert_eq!(
        collapsed(&ui),
        Some(InspectValue::List(vec![InspectValue::Text("first".into())]))
    );
    ui.set_viewport(Viewport::new(400.0, 300.0, 1.0)?)?;
    shown.set(false)?;
    Driver::new(&mut ui).settle()?;
    ui.set_viewport(Viewport::new(60.0, 300.0, 1.0)?)?;
    Driver::new(&mut ui).settle()?;
    assert_eq!(collapsed(&ui), Some(InspectValue::List(vec![])));
    Ok(())
}

/// Wrappers around content that show nothing of their own.
#[test]
fn a_wrapper_around_hidden_content_leaves_no_gap() -> TestResult {
    type Wrapping = fn(&Runtime, Element, &Signal<bool>) -> TestResult<Element>;
    let kinds: [(&str, Wrapping); 9] = [
        ("tooltip", |_, content, _| {
            Ok(Element::new("wrapper", Tooltip::new(content, "Help")))
        }),
        ("popover", |ui, content, _| {
            let popup = Element::new("popup", Label::new("Popup"));
            let popover = Popover::new(ui.signal(false), content, popup);
            Ok(Element::new("wrapper", popover))
        }),
        ("context menu", |ui, content, _| {
            let item = MenuItem::new("a", "A", |_: &mut EventContext| Ok(()));
            Ok(Element::new(
                "wrapper",
                ContextMenu::new(ui, content, vec![item])?,
            ))
        }),
        ("dialog", |ui, content, _| {
            let dialog = DialogController::new(ui);
            let body = Element::new("body", Label::new("Body"));
            Ok(Element::new("wrapper", Dialog::new(dialog, content, body)))
        }),
        ("quick pick", |ui, content, _| {
            let pick = QuickPick::new(QuickPickController::new(ui), content, |_, _| {
                Ok(PickChoice::Done)
            });
            Ok(Element::new("wrapper", pick))
        }),
        ("badge", |_, content, _| {
            Ok(Element::new("wrapper", Badged::new(content)))
        }),
        ("field", |_, content, _| {
            Ok(Element::new("wrapper", Field::new(content).label("Gain")))
        }),
        ("property", |_, content, _| {
            let rows = [Property::new("gain", "Gain", content)];
            Ok(Element::new("wrapper", PropertyGrid::new(rows)))
        }),
        ("banner", |_, _, shown| {
            let banner = Banner::new("Saved", []).visible_signal(shown.clone());
            Ok(Element::new("wrapper", banner))
        }),
    ];
    let alone = {
        let mut ui = runtime()?;
        ui.mount_tree(Element::new("host", Column::new([button("after")])))?;
        Driver::new(&mut ui).settle()?;
        bounds(&ui, "after")
    };
    for (name, wrap) in kinds {
        let mut ui = runtime()?;
        let shown = ui.signal(false);
        let wrapper = wrap(&ui, content("view", &shown), &shown)?;
        ui.mount_tree(Element::new(
            "host",
            Column::new([wrapper, button("after")]),
        ))?;
        Driver::new(&mut ui).settle()?;
        assert_eq!(bounds(&ui, "after"), alone, "{name}");
        shown.set(true)?;
        Driver::new(&mut ui).settle()?;
        assert_ne!(bounds(&ui, "after"), alone, "{name}, shown");
        shown.set(false)?;
        Driver::new(&mut ui).settle()?;
        assert_eq!(bounds(&ui, "after"), alone, "{name}, hidden again");
    }
    Ok(())
}

#[test]
fn a_composite_without_entries_leaves_no_gap() -> TestResult {
    let kinds: [fn() -> Element; 3] = [
        || Element::new("empty", Tabs::new([])),
        || Element::new("empty", Accordion::new([])),
        || Element::new("empty", PropertyGrid::new([])),
    ];
    for (index, kind) in kinds.into_iter().enumerate() {
        let mut ui = runtime()?;
        ui.mount_tree(Element::new("host", Column::new([kind(), button("after")])))?;
        Driver::new(&mut ui).settle()?;
        assert_eq!(bounds(&ui, "after").map(|b| b[1]), Some(0.0), "{index}");
    }
    Ok(())
}

#[test]
fn a_property_with_a_hidden_editor_closes_up() -> TestResult {
    let mut ui = runtime()?;
    let shown = ui.signal(false);
    let rows = [
        Property::new("first", "First", content("view", &shown)),
        Property::new("second", "Second", button("after")),
    ];
    ui.mount_tree(Element::new("host", PropertyGrid::new(rows)))?;
    Driver::new(&mut ui).settle()?;
    assert_eq!(bounds(&ui, "after").map(|b| b[1]), Some(0.0));
    shown.set(true)?;
    Driver::new(&mut ui).settle()?;
    assert!(bounds(&ui, "after").is_some_and(|b| b[1] > 20.0));
    Ok(())
}

struct NoRows;
impl ListItems for NoRows {
    fn len(&self) -> usize {
        0
    }
    fn key(&self, _: usize) -> Option<String> {
        None
    }
    fn build(&self, _: usize) -> Option<RowItem> {
        None
    }
}

#[test]
fn a_filter_over_a_hidden_collection_ends_below_its_field() -> TestResult {
    let mut ui = runtime()?;
    let shown = ui.signal(false);
    let source = ui.signal(ListSource::new(NoRows));
    let rows = ListFilter::new(&ui, source.read_only())?;
    let filter = CollectionFilter::new(&ui, rows, content("view", &shown));
    ui.mount_tree(Element::new(
        "host",
        Column::new([Element::new("filter", filter), button("after")]),
    ))?;
    Driver::new(&mut ui).settle()?;
    let field = bounds(&ui, "filter-field").ok_or("field")?;
    let filter = bounds(&ui, "filter").ok_or("filter")?;
    assert_eq!(filter[3], field[3]);
    Ok(())
}

#[test]
fn an_empty_edge_beside_another_edge_leaves_no_divider() -> TestResult {
    let empty = || Element::new("empty", Column::new([]));
    type Layout = fn(Element) -> RegionLayout;
    let kinds: [(&str, Layout); 4] = [
        ("opposite", |empty| {
            RegionLayout::new().top(button("after")).bottom(empty)
        }),
        ("opposite, first", |empty| {
            RegionLayout::new().top(empty).bottom(button("after"))
        }),
        ("across a fixed edge", |empty| {
            RegionLayout::new()
                .right(empty)
                .top(button("after"))
                .top_height(Length::from(80))
        }),
        ("a resizable fixed edge", |empty| {
            RegionLayout::new()
                .left(empty)
                .right(button("after"))
                .right_width(Length::from(80))
                .right_resizable(true)
        }),
    ];
    for (name, layout) in kinds {
        let mut ui = runtime()?;
        ui.mount_tree(Element::new("host", layout(empty())))?;
        Driver::new(&mut ui).settle()?;
        let dividers = ui
            .inspect()
            .components
            .into_iter()
            .filter(|component| component.visible)
            .filter_map(|component| component.details.semantics)
            .filter(|semantics| semantics.role == SemanticRole::Splitter)
            .count();
        assert_eq!(dividers, 0, "{name}");
    }
    Ok(())
}

#[test]
fn a_hidden_child_takes_no_space_whatever_its_minimum() -> TestResult {
    for name in ["column", "row", "wrap", "grid", "form", "toolbar"] {
        let mut ui = runtime()?;
        let children = vec![Element::new("hidden", Insistent), button("after")];
        let root = host(&ui, name, children)?;
        ui.mount_tree(root)?;
        Driver::new(&mut ui).settle()?;
        let after = bounds(&ui, "after");
        let mut ui = runtime()?;
        let root = host(&ui, name, vec![button("after")])?;
        ui.mount_tree(root)?;
        Driver::new(&mut ui).settle()?;
        assert_eq!(after, bounds(&ui, "after"), "{name}");
    }
    Ok(())
}

#[test]
fn an_open_overflow_surface_drops_a_group_that_empties() -> TestResult {
    let mut ui = runtime()?;
    ui.set_viewport(Viewport::new(100.0, 300.0, 1.0)?)?;
    let shown = ui.signal(true);
    let toolbar = Toolbar::new(
        &ui,
        [
            ToolGroup::new("first", [content("view", &shown)]),
            ToolGroup::new("second", [button("after")]).essential(),
        ],
    )?;
    // Beside free space below it, where the surface opens.
    let root = ui.mount_tree(Element::new(
        "root",
        Column::new([Element::new("host", toolbar)]),
    ))?;
    Driver::new(&mut ui).settle()?;
    let more = ui.find_descendant(&root, "more")?.ok_or("more")?;
    let button = ui.find_descendant(&more, "button")?.ok_or("button")?;
    ui.focus(&button)?;
    crate::support::press(&mut ui, KeyCode::Enter);
    Driver::new(&mut ui).settle()?;
    assert!(visible(&ui, "content"), "the surface is open");
    shown.set(false)?;
    Driver::new(&mut ui).settle()?;
    let collapsed = ui
        .inspect()
        .components
        .into_iter()
        .find_map(|component| component.details.properties.get("collapsed_keys").cloned());
    assert_eq!(collapsed, Some(InspectValue::List(vec![])));
    Ok(())
}

#[test]
fn no_container_shows_a_hidden_child_whatever_its_minimum() -> TestResult {
    type Holder = fn(&Runtime, Element) -> TestResult<Element>;
    let holders: [(&str, Holder); 9] = [
        ("grid", |_, hidden| {
            let cells = [button("beside"), hidden];
            let two = NonZeroU16::new(2).ok_or("columns")?;
            Ok(Element::new(
                "host",
                Grid::equal(two, Length::from(8), cells)?,
            ))
        }),
        ("container", |_, hidden| {
            let frame = Container::new(hidden).preferred_size(Size::from([200, 100]));
            Ok(Element::new("host", frame))
        }),
        ("group", |_, hidden| {
            Ok(Element::new("host", Group::new(hidden)))
        }),
        ("collapsible", |_, hidden| {
            Ok(Element::new(
                "host",
                Collapsible::new("Open", hidden).expanded(true),
            ))
        }),
        ("scroll area", |_, hidden| {
            Ok(Element::new("host", ScrollArea::new(hidden)))
        }),
        ("filter", |ui, hidden| {
            let source = ui.signal(ListSource::new(NoRows));
            let rows = ListFilter::new(ui, source.read_only())?;
            Ok(Element::new(
                "host",
                CollectionFilter::new(ui, rows, hidden),
            ))
        }),
        ("grown", |_, hidden| {
            let children = [button("beside"), hidden.with_grow(1)];
            Ok(Element::new("host", Row::new(children)))
        }),
        ("badge", |ui, hidden| {
            let badge = Badged::new(hidden).indicator(
                CornerPosition::TopRight,
                ColorRole::Primary,
                ui.signal(true),
            );
            let group = Group::new(Element::new("badge", badge));
            Ok(Element::new("host", group))
        }),
        ("tooltip", |_, hidden| {
            Ok(Element::new("host", Tooltip::new(hidden, "Help")))
        }),
    ];
    for (name, holder) in holders {
        let mut ui = runtime()?;
        let root = holder(&ui, Element::new("hidden", Insistent))?;
        ui.mount_tree(root)?;
        Driver::new(&mut ui).settle()?;
        let [_, _, width, height] = bounds(&ui, "hidden").ok_or(name)?;
        assert_eq!([width, height], [0.0, 0.0], "{name}");
        if name == "badge" {
            let badge = bounds(&ui, "badge").ok_or(name)?;
            assert_eq!([badge[2], badge[3]], [0.0, 0.0], "{name}");
        }
    }
    Ok(())
}

#[test]
fn a_split_takes_a_gap_exactly_while_a_child_takes_space() -> TestResult {
    let empty = || Element::new("empty", Column::new([]));
    let hidden = |ui: &Runtime| content("view", &ui.signal(false));
    let wide = Length::from(80);
    let gap = |layout: Element, ui: &mut Runtime| -> TestResult<bool> {
        ui.mount_tree(Element::new("host", Column::new([layout, button("after")])))?;
        Driver::new(ui).settle()?;
        let layout = bounds(ui, "layout").ok_or("layout")?;
        let after = bounds(ui, "after").ok_or("after")?;
        Ok(after[1] > layout[1] + layout[3])
    };
    let mut ui = runtime()?;
    let kept = RegionLayout::new()
        .top(hidden(&ui))
        .bottom(empty())
        .bottom_height(wide);
    assert!(gap(Element::new("layout", kept), &mut ui)?, "a kept edge");
    let mut ui = runtime()?;
    let gone = RegionLayout::new()
        .left(hidden(&ui))
        .left_width(wide)
        .right(empty());
    assert!(!gap(Element::new("layout", gone), &mut ui)?, "nothing left");
    let mut ui = runtime()?;
    let split = SplitPane::new(
        SplitAxis::TopBottom,
        empty(),
        Element::new("b", Column::new([])),
    )
    .sizing(SplitSizing::CONTENT_FIRST);
    assert!(
        gap(Element::new("layout", split), &mut ui)?,
        "the other child"
    );

    // The edge with its own width keeps it below an edge across.
    let mut ui = runtime()?;
    let three = RegionLayout::new()
        .right(Element::new("right", Column::new([])))
        .right_width(wide)
        .left(empty())
        .top(button("top"))
        .top_height(Length::from(60));
    ui.mount_tree(Element::new("host", three))?;
    Driver::new(&mut ui).settle()?;
    let right = bounds(&ui, "right").ok_or("right")?;
    assert!(right[3] > 100.0, "{right:?}");
    Ok(())
}

#[test]
fn hiding_a_control_itself_removes_what_frames_it() -> TestResult {
    type Kind = fn() -> Element;
    let kinds: [(&str, Kind); 3] = [
        ("field", || {
            Element::new("wrapper", Field::new(button("control")).label("Gain"))
        }),
        ("property", || {
            let rows = [Property::new("control", "Gain", button("editor"))];
            Element::new("wrapper", PropertyGrid::new(rows))
        }),
        ("badge", || {
            Element::new("wrapper", Badged::new(button("control")))
        }),
    ];
    for (name, kind) in kinds {
        let mut ui = runtime()?;
        let root = ui.mount_tree(Element::new("host", Column::new([kind(), button("after")])))?;
        Driver::new(&mut ui).settle()?;
        let control = ui.find_descendant(&root, "control")?.ok_or(name)?;
        ui.set_visible(&control, false)?;
        Driver::new(&mut ui).settle()?;
        assert_eq!(bounds(&ui, "after").map(|b| b[1]), Some(0.0), "{name}");
    }
    Ok(())
}

#[test]
fn a_hidden_property_leaves_the_label_column_and_the_tab_order() -> TestResult {
    let long = "A very long label of a property that is hidden";
    let mount = |label: &str, both: bool| -> TestResult<Runtime> {
        let mut ui = runtime()?;
        let shown = ui.signal(false);
        let mut rows = vec![Property::new("hidden", label, content("view", &shown))];
        if both {
            rows.push(Property::new("x", "X", button("editor")));
        }
        let grid = PropertyGrid::new(rows).resizable(true);
        ui.mount_tree(Element::new("grid", grid))?;
        Driver::new(&mut ui).settle()?;
        Ok(ui)
    };
    let editor = |ui: &Runtime| bounds(ui, "editor").map(|b| b[0]);
    assert_eq!(editor(&mount(long, true)?), editor(&mount("Y", true)?));
    let mut ui = mount(long, false)?;
    crate::support::press(&mut ui, KeyCode::Tab);
    Driver::new(&mut ui).settle()?;
    assert!(ui.inspect().components.iter().all(|c| !c.focused));
    Ok(())
}

#[test]
fn a_choice_or_path_without_entries_leaves_no_gap() -> TestResult {
    type Kind = fn(&Runtime) -> TestResult<Element>;
    let kinds: [(&str, Kind); 4] = [
        ("breadcrumb", |_| {
            Ok(Element::new("empty", Breadcrumb::new([], |_, _| Ok(()))?))
        }),
        ("radio", |ui| {
            let group = RadioGroup::<u8>::new(ui.signal(1), [])?;
            Ok(Element::new("empty", group))
        }),
        ("segmented", |ui| {
            let group = SegmentedControl::<u8>::new(ui.signal(1), [])?;
            Ok(Element::new("empty", group))
        }),
        ("inline", |ui| {
            let group = InlineChoice::<u8>::new(ui.signal(1), [])?;
            Ok(Element::new("empty", group))
        }),
    ];
    for (name, kind) in kinds {
        let mut ui = runtime()?;
        let empty = kind(&ui)?;
        ui.mount_tree(Element::new("host", Column::new([empty, button("after")])))?;
        Driver::new(&mut ui).settle()?;
        assert_eq!(bounds(&ui, "after").map(|b| b[1]), Some(0.0), "{name}");
    }
    Ok(())
}

/// Presents its second child as a modal dialog until that is dismissed.
struct Presenter {
    column: Column,
    dismissed: Option<SurfaceDismissal>,
}
impl Component for Presenter {
    fn take_children(&mut self) -> Vec<Element> {
        self.column.take_children()
    }
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn child_surface(&self, key: &str) -> Option<SurfaceKind> {
        (key == "hidden").then_some(SurfaceKind::Dialog)
    }
    fn child_visible(&self, key: &str) -> bool {
        key != "hidden" || self.dismissed.is_none()
    }
    fn inspect(&self) -> ComponentDetails {
        let mut details = ComponentDetails::default();
        let dismissed = format!("{:?}", self.dismissed);
        let value = InspectValue::Text(dismissed);
        details.properties.insert("dismissed".into(), value);
        details
    }
    fn dismiss_surface(
        &mut self,
        cx: &mut EventContext,
        reason: SurfaceDismissal,
    ) -> Result<(), RuntimeError> {
        self.dismissed = Some(reason);
        cx.invalidate(Invalidation::Layout);
        Ok(())
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        self.column.arrange(cx, size)
    }
}

#[test]
fn hidden_content_shows_nothing_as_a_root() -> TestResult {
    let mut ui = runtime()?;
    ui.mount_tree(Element::new("hidden", Insistent))?;
    Driver::new(&mut ui).settle()?;
    let [_, _, width, height] = bounds(&ui, "hidden").ok_or("hidden")?;
    assert_eq!([width, height], [0.0, 0.0]);
    Ok(())
}

#[test]
fn a_dialog_that_is_hidden_itself_closes_instead_of_covering_the_window() -> TestResult {
    let owner = |child| Presenter {
        column: Column::new([button("main"), child]),
        dismissed: None,
    };
    for (child, dismissed) in [
        (button("hidden"), "None"),
        (Element::new("hidden", Insistent), "Some(NoSpace)"),
    ] {
        let mut ui = runtime()?;
        ui.mount_tree(Element::new("owner", owner(child)))?;
        Driver::new(&mut ui).settle()?;
        let reason = ui
            .inspect()
            .components
            .into_iter()
            .find_map(|component| component.details.properties.get("dismissed").cloned());
        assert_eq!(reason, Some(InspectValue::Text(dismissed.into())));
    }
    Ok(())
}

#[test]
fn hiding_the_content_of_a_lone_edge_removes_its_divider() -> TestResult {
    let mut ui = runtime()?;
    let layout = RegionLayout::new()
        .right(button("side"))
        .right_width(Length::from(80))
        .top(button("top"))
        .top_height(Length::from(60));
    let root = ui.mount_tree(Element::new("host", layout))?;
    Driver::new(&mut ui).settle()?;
    let dividers = |ui: &Runtime| {
        let splitter = |component: &ComponentInspection| {
            component
                .details
                .semantics
                .as_ref()
                .is_some_and(|semantics| semantics.role == SemanticRole::Splitter)
        };
        ui.inspect()
            .components
            .iter()
            .filter(|c| splitter(c))
            .count()
    };
    assert_eq!(dividers(&ui), 1);
    let right = ui.find_descendant(&root, "side")?.ok_or("side")?;
    ui.set_visible(&right, false)?;
    Driver::new(&mut ui).settle()?;
    assert_eq!(dividers(&ui), 0);
    Ok(())
}
