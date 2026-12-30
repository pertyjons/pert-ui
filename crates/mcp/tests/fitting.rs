//! What `ui_check` says of controls and texts that do not fit where they are.
use pert_ui::{Viewport, prelude::*};
use pert_ui_mcp::{HostKind, ToolGrants, ToolHost, ToolOptions};
use serde_json::{Value, json};
use std::time::Duration;

type Checked<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// Mounts `content` in a window of 400 by 300 and checks it with `arguments`.
fn check(
    content: impl FnOnce(&mut Runtime) -> Checked<Element>,
    arguments: Value,
) -> Checked<Value> {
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
    let mut call = session.call("ui_check", arguments);
    loop {
        ui.flush(ui.now())?;
        if let Some(result) = call.try_result() {
            return Ok(result?.structured);
        }
        std::thread::sleep(Duration::from_micros(200));
    }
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
