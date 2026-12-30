//! What `ui_check` says of controls and texts that do not fit where they are.
use pert_ui::{
    EdgeMode, PointerKind, ToolEdge, ToolWindow, ToolWindowController, ToolWindowLayout, Viewport,
    prelude::*, testing::Driver,
};
use pert_ui_mcp::{HostKind, ToolGrants, ToolHost, ToolOptions, ToolSession};
use serde_json::{Value, json};
use std::time::Duration;

type Checked<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// A window of 400 by 300 with something in it, and a client that can check it.
struct Page {
    ui: Runtime,
    session: ToolSession,
    _tools: ToolHost,
}

impl Page {
    fn new(content: impl FnOnce(&mut Runtime) -> Checked<Element>) -> Checked<Self> {
        let mut ui = Runtime::with_fonts(FontSource::fixed(
            FontData::from_static(pert_ui_noto::SANS),
            FontData::from_static(pert_ui_noto::SANS_MONO),
        )?);
        ui.set_viewport(Viewport::new(400.0, 300.0, 1.0)?)?;
        let content = content(&mut ui)?;
        ui.mount_tree(content)?;
        ui.flush(Duration::ZERO)?;
        let tools = ToolHost::attach(&mut ui, ToolOptions::new("Test", HostKind::Headless))?;
        let session = tools.client().open_session(ToolGrants::new())?;
        Ok(Self {
            ui,
            session,
            _tools: tools,
        })
    }
    fn check(&mut self, arguments: Value) -> Checked<Value> {
        let mut call = self.session.call("ui_check", arguments);
        loop {
            self.ui.flush(self.ui.now())?;
            if let Some(result) = call.try_result() {
                return Ok(result?.structured);
            }
            std::thread::sleep(Duration::from_micros(200));
        }
    }
}

/// Mounts `content` and checks it with `arguments`.
fn check(
    content: impl FnOnce(&mut Runtime) -> Checked<Element>,
    arguments: Value,
) -> Checked<Value> {
    Page::new(content)?.check(arguments)
}

fn codes(list: &Value) -> Vec<&str> {
    let list = list.as_array().into_iter().flatten();
    list.filter_map(|issue| issue["code"].as_str()).collect()
}

fn sized(content: Element, width: f32, height: f32) -> Checked<Container> {
    Ok(Container::new(content).preferred_size(Size::new(width, height)?))
}

/// Three buttons in a box that has room for one and a half.
fn low_box() -> Checked<Element> {
    let button = |name: &str| Element::new(name, Button::new(name, |_| Ok(())));
    let buttons = Column::new(["Open", "Save", "Close"].map(button));
    let content = Element::new("buttons", buttons);
    let limits = SizeLimits::new(Size::ZERO, Constraints::new(None, Some(56.0))?)?;
    Ok(Element::new(
        "low",
        Container::new(content).size_limits(limits),
    ))
}

/// The names in the messages, each with how much of it is in view.
fn assert_low_box(found: &Value) {
    assert_eq!(found["status"], "issues", "{found}");
    assert_eq!(codes(&found["errors"]), ["cut_off", "cut_off"], "{found}");
    let message = |index: usize| found["errors"][index]["message"].to_string();
    assert!(message(0).contains("Save") && message(0).contains("only"));
    assert!(message(1).contains("Close") && message(1).contains("none"));
}

#[test]
fn what_a_low_box_leaves_out_is_cut_off() -> Checked {
    let found = check(
        |_| Ok(Element::new("page", Column::new([low_box()?]))),
        json!({}),
    )?;
    assert_low_box(&found);
    // What cut it off is told after it.
    let components = found["errors"][0]["components"].as_array();
    assert_eq!(components.map(Vec::len), Some(2), "{found}");
    Ok(())
}

#[test]
fn what_scrolls_into_view_is_not_cut_off() -> Checked {
    let list = |_: &mut Runtime| -> Checked<Element> {
        let button = |row: usize| {
            Element::new(
                format!("row-{row}"),
                Button::new(format!("Row {row}"), |_| Ok(())),
            )
        };
        let rows = Column::new((0..40).map(button));
        let area = ScrollArea::new(Element::new("rows", rows));
        Ok(Element::new(
            "area",
            sized(Element::new("scroll", area), 200.0, 100.0)?,
        ))
    };
    let found = check(list, json!({}))?;
    assert_eq!(found["error_count"], 0, "{found}");
    Ok(())
}

/// Scrolling moves the low box, not what it cuts off.
#[test]
fn a_low_box_cuts_off_inside_what_scrolls_too() -> Checked {
    let nested = |_: &mut Runtime| -> Checked<Element> {
        let after = Element::new("after", Label::new("After"));
        let area = ScrollArea::new(Element::new("rows", Column::new([low_box()?, after])));
        Ok(Element::new(
            "page",
            Column::new([Element::new("scroll", area)]),
        ))
    };
    let found = check(nested, json!({}))?;
    assert!(codes(&found["errors"]).contains(&"cut_off"), "{found}");
    Ok(())
}

#[test]
fn text_that_overflows_is_an_error_and_an_ellipsis_is_advice() -> Checked {
    const TEXT: &str = "A caption of several words that needs three lines here";
    let texts = |_: &mut Runtime| -> Checked<Element> {
        let short = Label::new(TEXT).overflow(TextOverflow::Ellipsis);
        Ok(Element::new(
            "texts",
            Column::new([
                Element::new(
                    "low",
                    sized(Element::new("text", Label::new(TEXT)), 120.0, 30.0)?,
                ),
                Element::new(
                    "high",
                    sized(Element::new("text", Label::new(TEXT)), 120.0, 120.0)?,
                ),
                Element::new("short", sized(Element::new("text", short), 120.0, 30.0)?),
            ]),
        ))
    };
    let found = check(texts, json!({ "advisories": true }))?;
    assert_eq!(codes(&found["errors"]), ["text_overflows"], "{found}");
    assert_eq!(codes(&found["advisories"]), ["shortened_text"], "{found}");
    let message = found["advisories"][0]["message"].to_string();
    assert!(message.contains('…'), "{message}");
    // Advice is counted and not told unless it is asked for.
    let found = check(texts, json!({}))?;
    assert_eq!(found["advisory_count"], 1);
    assert_eq!(found.get("advisories"), None);
    Ok(())
}

fn button(name: &str) -> Element {
    Element::new(name, Button::new(name, |_| Ok(())))
}

/// A fixed view and the page of a tab look like what scrolls, and do not.
#[test]
fn what_cannot_scroll_does_not_excuse_what_it_cuts_off() -> Checked {
    let fixed = |_: &mut Runtime| -> Checked<Element> {
        let buttons = Column::new(["Open", "Save", "Close"].map(button));
        let area = ScrollArea::new(Element::new("buttons", buttons)).axes(ScrollAxes::None);
        let area = sized(Element::new("fixed", area), 200.0, 56.0)?;
        Ok(Element::new(
            "page",
            Column::new([Element::new("box", area)]),
        ))
    };
    assert_low_box(&check(fixed, json!({}))?);
    let tabs = |_: &mut Runtime| -> Checked<Element> {
        let page = Element::new("page", Column::new([low_box()?]));
        let tabs = Tabs::new([Tab::new("one", "One", page)]);
        Ok(Element::new("tabs", tabs))
    };
    assert_low_box(&check(tabs, json!({}))?);
    Ok(())
}

/// What is behind a popover does not scroll what is in it.
#[test]
fn a_popover_is_not_in_what_scrolls_behind_it() -> Checked {
    let found = check(
        |ui| {
            let popover = Popover::new(ui.signal(true), button("Anchor"), low_box()?);
            let mut rows = vec![Element::new("popover", popover)];
            rows.extend((0..40).map(|row| Element::new(format!("row-{row}"), Label::new("Row"))));
            let area = ScrollArea::new(Element::new("rows", Column::new(rows)));
            Ok(Element::new("scroll", area))
        },
        json!({}),
    )?;
    assert_low_box(&found);
    Ok(())
}

/// Rows with these buttons in every cell.
struct Buttons(&'static [&'static str]);
impl TableItems for Buttons {
    fn len(&self) -> usize {
        40
    }
    fn key(&self, index: usize) -> Option<String> {
        (index < self.len()).then(|| format!("r{index}"))
    }
    fn cell(&self, index: usize, column: &str) -> Option<Element> {
        let buttons = self.0.iter().map(|name| button(name));
        (index < self.len()).then(|| Element::new(column, Row::new(buttons)))
    }
}

fn table(names: &'static [&'static str], frozen: usize) -> Checked<Page> {
    Page::new(|ui| {
        let column = |key: &str| Ok(TableColumn::new(key, key).width(Length::new(150.0)?));
        let columns: Checked<Vec<_>> = ["a", "b", "c", "d"].into_iter().map(column).collect();
        let state = TableController::new(
            ui,
            ListSelection::new(ui, SelectionMode::Single),
            columns?,
            TableSource::new(Buttons(names)),
        )?;
        let table = Table::new(&state, 32.0)?.frozen_columns(frozen);
        Ok(Element::new("table", table))
    })
}

/// The columns that scroll go in behind the ones that stay.
#[test]
fn a_scrolled_table_cuts_nothing_off() -> Checked {
    for frozen in [0, 1] {
        let mut page = table(&["Edit"], frozen)?;
        // Halfway into a button, sideways and then down.
        for by in [Point::new(40.0, 0.0)?, Point::new(0.0, 45.0)?] {
            let mut driver = Driver::new(&mut page.ui);
            driver.pointer(Point::new(250.0, 150.0)?, PointerKind::Scroll(by))?;
        }
        let found = page.check(json!({}))?;
        assert_eq!(codes(&found["errors"]), [""; 0], "{frozen} {found}");
    }
    Ok(())
}

/// Scrolling moves the cell, and not what is too wide for it.
#[test]
fn a_cell_that_is_too_narrow_cuts_off_what_is_in_it() -> Checked {
    for frozen in [0, 1] {
        let found = table(&["Edit", "Duplicate", "Delete"], frozen)?.check(json!({}))?;
        assert_ne!(found["error_count"], 0, "{frozen} {found}");
    }
    Ok(())
}

#[test]
fn an_empty_label_overflows_nothing() -> Checked {
    let empty = |label: Label| sized(Element::new("text", label), 100.0, 6.0);
    let labels = |_: &mut Runtime| -> Checked<Element> {
        Ok(Element::new(
            "page",
            Column::new([
                Element::new("empty", empty(Label::new(""))?),
                Element::new("reserved", empty(Label::new("").reserve_line(true))?),
            ]),
        ))
    };
    assert_eq!(check(labels, json!({}))?["error_count"], 0);
    Ok(())
}

/// A tool window that is too narrow for its actions leaves them out.
#[test]
fn what_a_narrow_tool_window_hides_is_not_cut_off() -> Checked {
    for (width, hidden) in [(240.0, false), (90.0, true)] {
        let controller = ToolWindowController::new();
        let mut page = Page::new(|_| {
            let refresh = Button::icon(Icon::Search, "Refresh", |_| Ok(()));
            let files = ToolWindow::new("files", "Files and folders", button("body"))
                .icon(Icon::Folder)
                .actions(Element::new("refresh", refresh))
                .extent(Length::new(width)?);
            let layout = ToolWindowLayout::new(button("main"))
                .edge(ToolEdge::Left, EdgeMode::Stripe)
                .window(files)
                .controller(&controller);
            Ok(Element::new("layout", layout))
        })?;
        controller.expand("files")?;
        let found = page.check(json!({}))?;
        let all = page.ui.inspect().components;
        let refresh = all.iter().find(|component| component.key == "refresh");
        let clip = refresh.and_then(|refresh| refresh.details.validation.clip);
        assert_eq!(clip.map(|clip| clip[2] <= 0.0), Some(hidden), "{width}");
        assert_eq!(codes(&found["errors"]), [""; 0], "{width} {found}");
    }
    Ok(())
}

/// The value beside it has room, so only the label is shortened.
#[test]
fn a_shortened_label_beside_a_value_is_told() -> Checked {
    let found = check(
        |ui| {
            let field = InlineInteger::new(ui.signal(5_i64)).range(0, 100)?;
            let field = field.label("A label that is far too long for the room it has");
            Ok(Element::new(
                "box",
                Column::new([Element::new(
                    "narrow",
                    sized(Element::new("field", field), 140.0, 32.0)?,
                )]),
            ))
        },
        json!({ "advisories": true }),
    )?;
    assert_eq!(codes(&found["advisories"]), ["shortened_text"], "{found}");
    Ok(())
}

#[test]
fn a_control_that_goes_further_out_of_view_is_the_same_problem() -> Checked {
    let mut page = Page::new(|_| {
        let buttons = Column::new(["Open", "Save"].map(button));
        let page = ScrollArea::new(Element::new("buttons", buttons)).axes(ScrollAxes::None);
        Ok(Element::new("page", page))
    })?;
    let mut earlier: Option<Value> = None;
    // Room for one and a half, for one, and for one and a half again.
    for (height, parts) in [(48.0, 2), (20.0, 1), (48.0, 2)] {
        page.ui.set_viewport(Viewport::new(400.0, height, 1.0)?)?;
        let arguments = earlier
            .as_ref()
            .map_or(json!({}), |since| json!({ "since": since }));
        let found = page.check(arguments)?;
        let last = found["errors"].as_array().and_then(|errors| errors.last());
        let components = last.and_then(|error| error["components"].as_array());
        assert_eq!(components.map(Vec::len), Some(parts), "{height} {found}");
        if earlier.is_some() {
            assert_eq!(found["resolved_count"], if height > 40.0 { 1 } else { 0 });
            assert_eq!(found["new_count"], if height > 40.0 { 0 } else { 1 });
        }
        earlier = Some(found["observation"].clone());
    }
    Ok(())
}
