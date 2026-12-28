//! `ui_diff` and `ui_check` before and after a change, over components that
//! change, move out of view, go away and are replaced.
use pert_ui::{Viewport, prelude::*};
use pert_ui_mcp::{HostKind, ToolError, ToolGrants, ToolHost, ToolOptions, ToolSession};
use serde_json::{Value, json};
use std::time::Duration;

type Checked<T = ()> = Result<T, Box<dyn std::error::Error>>;

struct Fixture {
    ui: Runtime,
    on: Signal<bool>,
    meter: Signal<String>,
    notes: Signal<String>,
    generation: Signal<u32>,
    root: WidgetId,
    session: ToolSession,
    _tools: ToolHost,
}

impl Fixture {
    fn new() -> Checked<Self> {
        let mut ui = Runtime::with_fonts(FontSource::fixed(
            FontData::from_static(pert_ui_noto::SANS),
            FontData::from_static(pert_ui_noto::SANS_MONO),
        )?);
        ui.set_viewport(Viewport::new(400.0, 300.0, 1.0)?)?;
        let (on, generation) = (ui.signal(false), ui.signal(0));
        let (meter, notes) = (ui.signal("0 dB".to_owned()), ui.signal(String::new()));
        let meters = Column::new([Element::new("level", Label::new(meter.read_only()))]);
        let page = Column::new([
            Element::new("on", Checkbox::new(on.clone(), "Enabled")),
            Element::new("notes", TextField::new(notes.clone())).with_label("Notes"),
            Element::new("meters", meters),
            Element::new(
                "replaced",
                Dynamic::new(generation.read_only(), |_, generation| {
                    // Another kind of component mounts anew under the same key.
                    if generation % 2 == 0 {
                        Element::new("item", Button::new("Item", |_| Ok(())))
                    } else {
                        let key = format!("item-{generation}");
                        Element::new(key, Button::new("Item", |_| Ok(())))
                    }
                }),
            ),
        ]);
        let tabs = Tabs::new([
            Tab::new("first", "First", Element::new("page", page)),
            Tab::new("second", "Second", Element::new("note", Label::new("Note"))),
        ]);
        let root = ui.mount_tree(Element::new("tabs", tabs))?;
        ui.flush(Duration::ZERO)?;
        let options = ToolOptions::new("Test", HostKind::Headless)
            .grants(ToolGrants::new().input(true))
            .call_timeout(Duration::from_secs(5));
        let tools = ToolHost::attach(&ui, &root, options)?;
        let session = tools.client().open_session(tools.client().grants())?;
        Ok(Self {
            ui,
            on,
            meter,
            notes,
            generation,
            root,
            session,
            _tools: tools,
        })
    }

    fn try_ask(&mut self, tool: &str, arguments: Value) -> Checked<Result<Value, ToolError>> {
        let mut call = self.session.call(tool, arguments);
        loop {
            self.ui.flush(self.ui.now())?;
            if let Some(result) = call.try_result() {
                return Ok(result.map(|output| output.structured));
            }
            std::thread::sleep(Duration::from_micros(200));
        }
    }

    fn ask(&mut self, tool: &str, arguments: Value) -> Checked<Value> {
        Ok(self.try_ask(tool, arguments)??)
    }

    fn id(&mut self, key: &str) -> Checked<Value> {
        let mut found = self.ask("ui_inspect", json!({ "key": key }))?;
        assert_eq!(found["matched"], 1, "{key}");
        Ok(found["components"][0]["id"].take())
    }
}

#[test]
fn a_change_is_told_with_its_old_and_new_state() -> Checked {
    let mut f = Fixture::new()?;
    let before = f.ask("ui_inspect", json!({ "structure": true }))?;
    let same = f.ask("ui_diff", json!({ "since": before["observation"] }))?;
    assert_eq!(
        (&same["same"], &same["changes"]),
        (&json!(true), &json!([]))
    );

    f.on.set(true)?;
    f.meter.set("-3 dB".to_owned())?;
    let after = f.ask("ui_diff", json!({ "since": before["observation"] }))?;
    assert_eq!(after["counts"], json!({ "changed": 2 }), "{after}");
    let enabled = &after["changes"][0];
    assert_eq!(
        (&enabled["change"], &enabled["name"]),
        (&json!("changed"), &json!("Enabled"))
    );
    assert_eq!(
        enabled["fields"],
        json!({ "value": { "from": false, "to": true } })
    );

    // The answer can be compared with in turn, and earlier ones still can.
    let since = json!({ "since": after["observation"] });
    assert_eq!(f.ask("ui_diff", since)?["same"], true);
    f.on.set(false)?;
    f.meter.set("0 dB".to_owned())?;
    let back = f.ask("ui_diff", json!({ "since": before["observation"] }))?;
    assert_eq!(back["same"], true, "{back}");
    Ok(())
}

#[test]
fn live_values_can_be_left_out() -> Checked {
    let mut f = Fixture::new()?;
    let meters = f.id("meters")?;
    let before = f.ask("ui_inspect", json!({}))?["observation"].take();
    f.meter.set("-6 dB".to_owned())?;
    let diff = |more: Value| {
        let mut arguments = more;
        arguments["since"] = before.clone();
        arguments
    };
    let all = f.ask("ui_diff", diff(json!({})))?;
    assert_eq!(all["counts"], json!({ "changed": 1 }));
    // The container was not in the answer, which has only what has a role.
    let without = f.ask("ui_diff", diff(json!({ "ignore_ids": [meters] })))?;
    assert_eq!(without["same"], true, "{without}");
    let text = json!({ "ignore": ["name", "value"] });
    assert_eq!(f.ask("ui_diff", diff(text))?["same"], true);
    let wrong = f.try_ask("ui_diff", diff(json!({ "ignore": ["colour"] })))?;
    assert!(matches!(wrong, Err(ToolError::InvalidArguments(_))));
    Ok(())
}

#[test]
fn what_went_away_is_told_from_what_is_hidden() -> Checked {
    let mut f = Fixture::new()?;
    let before = f.ask("ui_inspect", json!({ "role": "Button" }))?;
    let item = before["components"][0]["id"].clone();
    // Mounted anew twice: the same place, another component.
    for generation in [1, 2] {
        f.generation.set(generation)?;
        f.ui.flush(f.ui.now())?;
    }
    let after = f.ask("ui_diff", json!({ "since": before["observation"] }))?;
    assert_eq!(after["counts"], json!({ "replaced": 1 }), "{after}");
    let replaced = &after["changes"][0];
    assert_eq!((&replaced["was"], &replaced["fields"]), (&item, &json!({})));
    assert_ne!(replaced["id"], item);

    let since = json!({ "since": after["observation"] });
    f.generation.set(3)?;
    let moved = f.ask("ui_diff", since)?;
    let counts = json!({ "appeared": 1, "disappeared": 1 });
    assert_eq!(moved["counts"], counts, "{moved}");

    let before = f.ask("ui_inspect", json!({ "role": "Checkbox" }))?;
    let tab = f.ask("ui_inspect", json!({ "role": "TabList", "items": true }))?;
    let tab = &tab["components"][0]["id"];
    let steps = json!([{ "do": "click", "id": tab, "item_name": "Second" }]);
    f.ask("ui_input", json!({ "steps": steps }))?;
    let hidden = f.ask("ui_diff", json!({ "since": before["observation"] }))?;
    let counts = json!({ "no_longer_matches": 1 });
    assert_eq!(hidden["counts"], counts, "{hidden}");
    let placement = &hidden["changes"][0]["fields"]["placement"];
    assert_eq!(placement, &json!({ "from": "in_view", "to": "hidden" }));
    Ok(())
}

#[test]
fn a_long_text_differs_where_it_is_cut() -> Checked {
    let mut f = Fixture::new()?;
    f.notes.set("x".repeat(3000))?;
    let before = f.ask("ui_inspect", json!({ "role": "TextInput" }))?;
    f.notes.set(format!("{}y", "x".repeat(3000)))?;
    let after = f.ask("ui_diff", json!({ "since": before["observation"] }))?;
    let value = &after["changes"][0]["fields"]["value"];
    assert_eq!(value["differs_beyond_what_is_reported"], true, "{after}");
    Ok(())
}

#[test]
fn only_a_kept_observation_is_compared_with() -> Checked {
    let mut f = Fixture::new()?;
    let info = f.ask("ui_info", Value::Null)?;
    let other = f.try_ask("ui_diff", json!({ "since": info["observation"] }))?;
    assert_eq!(other, Err(ToolError::ExpiredObservation));
    let first = f.ask("ui_inspect", json!({ "key": "on" }))?;
    for _ in 0..8 {
        f.ask("ui_inspect", json!({ "key": "on" }))?;
    }
    let old = f.try_ask("ui_diff", json!({ "since": first["observation"] }))?;
    assert_eq!(old, Err(ToolError::ExpiredObservation));
    let missing = f.try_ask("ui_diff", json!({}))?;
    assert!(matches!(missing, Err(ToolError::InvalidArguments(_))));
    Ok(())
}

/// Two roots on top of each other are an error that comes and goes.
#[test]
fn a_check_tells_what_a_change_broke_and_repaired() -> Checked {
    let mut f = Fixture::new()?;
    let before = f.ask("ui_check", Value::Null)?;
    let page = f.id("page")?;
    let second =
        f.ui.mount_tree(Element::new("second", Label::new("In the way")))?;
    let after = f.ask("ui_check", json!({ "since": before["observation"] }))?;
    if !cfg!(debug_assertions) {
        assert_eq!(after["status"], "unavailable");
        return Ok(());
    }
    assert_eq!(before["status"], "clean", "{before}");
    assert_eq!(after["status"], "issues");
    assert_eq!(after["new"], after["errors"]);
    assert_eq!(after["new"].as_array().map(Vec::len), Some(1), "{after}");
    let again = f.ask("ui_check", json!({ "since": after["observation"] }))?;
    assert_eq!(
        (&again["new"], &again["resolved"]),
        (&json!([]), &json!([]))
    );

    // The problem is between the two roots, and not inside the page.
    let inside = f.ask("ui_check", json!({ "within": page }))?;
    assert_eq!(
        (&inside["status"], &inside["error_count"]),
        (&json!("clean"), &json!(0))
    );
    let root = f.ui.inspection_id(&f.root)?;
    let outside = f.ask("ui_check", json!({ "within": root }))?;
    assert_eq!(outside["error_count"], 1);

    f.ui.unmount(&second)?;
    let since = after["observation"].clone();
    let repaired = f.ask("ui_check", json!({ "since": since }))?;
    assert_eq!(repaired["resolved"], after["new"], "{repaired}");
    let inside = f.ask("ui_check", json!({ "since": since, "within": page }))?;
    assert_eq!(
        (&inside["resolved"], &inside["resolved_elsewhere"]),
        (&json!([]), &json!(1))
    );
    // An observation, but not of a check.
    let other = f.ask("ui_inspect", json!({ "key": "on" }))?["observation"].take();
    let unknown = f.try_ask("ui_check", json!({ "since": other }))?;
    assert_eq!(unknown, Err(ToolError::ExpiredObservation));
    Ok(())
}
