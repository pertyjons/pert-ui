//! `ui_diff` and `ui_check` before and after a change, over components that
//! change, move out of view, go away and are replaced.
use pert_ui::{Viewport, prelude::*};
use pert_ui_mcp::{HostKind, ToolError, ToolGrants, ToolHost, ToolOptions, ToolSession};
use serde_json::{Value, json};
use std::time::Duration;

type Checked<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// Puts its children on top of each other, which is an error.
struct Pile(Vec<Element>);
impl pert_ui::Component for Pile {
    fn update(&mut self, _: &mut pert_ui::component::UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.0)
    }
}

struct Fixture {
    ui: Runtime,
    mode: Signal<u32>,
    piled: Signal<bool>,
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
        let (mode, piled) = (ui.signal(0), ui.signal(false));
        let modes = [Choice::new(0, "Slow"), Choice::new(1, "Fast")];
        let meters = Column::new([
            Element::new("level", Label::new(meter.read_only())),
            // It works through a part without a path of its own.
            Element::new("mode", Select::new(&ui, mode.clone(), modes)?),
        ]);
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
        let pile = Dynamic::new(piled.read_only(), |_, piled| {
            let label = |key: &str| Element::new(key, Button::new(key, |_| Ok(())));
            let children = if *piled {
                vec![label("one"), label("two")]
            } else {
                vec![label("one")]
            };
            let key = if *piled { "pile" } else { "single" };
            let inner = Element::new("inner", Pile(children));
            Element::new(key, Column::new([inner]))
        });
        let far = Element::new("k".repeat(5000), Button::new("Far", |_| Ok(())));
        let page = Column::new([Element::new("rest", page), Element::new("piles", pile), far]);
        let tabs = Tabs::new([
            Tab::new("first", "First", Element::new("page", page)),
            Tab::new("second", "Second", Element::new("note", Label::new("Note"))),
        ]);
        let root = ui.mount_tree(Element::new("tabs", tabs))?;
        ui.flush(Duration::ZERO)?;
        let options = ToolOptions::new("Test", HostKind::Headless)
            .grants(ToolGrants::new().input(true))
            .call_timeout(Duration::from_secs(5));
        let tools = ToolHost::attach(&mut ui, options)?;
        let session = tools.client().open_session(tools.client().grants())?;
        Ok(Self {
            ui,
            mode,
            piled,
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
    f.mode.set(1)?;
    let diff = |more: Value| {
        let mut arguments = more;
        arguments["since"] = before.clone();
        arguments
    };
    let all = f.ask("ui_diff", diff(json!({})))?;
    let changed = all["counts"]["changed"].as_u64();
    assert!(changed >= Some(2), "{all}");
    // The container was not in the answer, which has only what has a role.
    let without = f.ask("ui_diff", diff(json!({ "ignore_ids": [meters] })))?;
    assert_eq!(without["same"], true, "{without}");
    f.mode.set(0)?;
    let text = json!({ "ignore": ["name", "value"] });
    assert_eq!(f.ask("ui_diff", diff(text))?["same"], true);
    let wrong = f.try_ask("ui_diff", diff(json!({ "ignore": ["colour"] })))?;
    assert!(matches!(wrong, Err(ToolError::InvalidArguments(_))));
    Ok(())
}

#[test]
fn what_went_away_is_told_from_what_is_hidden() -> Checked {
    let mut f = Fixture::new()?;
    let before = f.ask("ui_inspect", json!({ "role": "Button", "paths": true }))?;
    let item = f.ask("ui_inspect", json!({ "name": "Item" }))?["components"][0]["id"].take();
    assert!(item.is_number());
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
    assert_eq!(
        (&replaced["key"], replaced["path"].is_array()),
        (&json!("item"), true)
    );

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
    // One that is in use stays, though each comparison is kept as well.
    let first = f.ask("ui_inspect", json!({ "key": "on" }))?;
    let check = f.ask("ui_check", Value::Null)?;
    for _ in 0..20 {
        f.ask("ui_diff", json!({ "since": first["observation"] }))?;
        f.ask("ui_check", json!({ "since": check["observation"] }))?;
    }
    // The tools do not take each other's cursors, nor a cursor and a filter.
    let first = f.ask("ui_inspect", json!({ "limit": 1 }))?;
    let since = first["observation"].clone();
    let cursor = &first["next_cursor"];
    f.on.set(true)?;
    f.meter.set("1 dB".to_owned())?;
    let changes = f.ask("ui_diff", json!({ "since": since, "limit": 1 }))?;
    let other = &changes["next_cursor"];
    let rest = f.ask("ui_diff", json!({ "cursor": other }))?;
    assert_eq!(rest["changes"].as_array().map(Vec::len), Some(1));
    for (tool, arguments) in [
        ("ui_diff", json!({})),
        ("ui_diff", json!({ "since": 0 })),
        ("ui_check", json!({ "since": 0 })),
        ("ui_diff", json!({ "cursor": cursor })),
        ("ui_inspect", json!({ "cursor": other })),
        ("ui_inspect", json!({ "cursor": cursor, "role": "Button" })),
    ] {
        let wrong = f.try_ask(tool, arguments.clone())?;
        assert!(
            matches!(wrong, Err(ToolError::InvalidArguments(_))),
            "{arguments}"
        );
    }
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

/// What was wrong with a part that has been taken away was wrong there.
#[test]
fn a_problem_goes_away_with_its_component() -> Checked {
    let mut f = Fixture::new()?;
    f.piled.set(true)?;
    let before = f.ask("ui_check", Value::Null)?;
    if !cfg!(debug_assertions) {
        assert_eq!(before["status"], "unavailable");
        return Ok(());
    }
    assert_eq!(before["status"], "issues", "{before}");
    let (piles, rest, pile) = (f.id("piles")?, f.id("rest")?, f.id("pile")?);
    f.piled.set(false)?;
    let since = &before["observation"];
    let there = f.ask("ui_check", json!({ "since": since, "within": piles }))?;
    assert_eq!(there["status"], "clean", "{there}");
    assert_eq!(there["resolved"], before["errors"]);
    assert_eq!(there["resolved_count"], before["error_count"]);
    assert_eq!(there["resolved_elsewhere"], 0);
    let elsewhere = f.ask("ui_check", json!({ "since": since, "within": rest }))?;
    assert_eq!(elsewhere["resolved_count"], 0);
    assert_eq!(elsewhere["resolved_elsewhere"], before["error_count"]);
    // What is not there is not clean.
    let gone = f.ask("ui_check", json!({ "since": since, "within": pile }))?;
    assert_eq!(gone["status"], "gone");
    assert_eq!(gone["resolved_count"], before["error_count"]);
    Ok(())
}

/// Also when nobody asked for what was between them, and all of it is gone.
#[test]
fn what_is_ignored_stays_so_when_it_is_gone() -> Checked {
    let mut f = Fixture::new()?;
    f.piled.set(true)?;
    let before = f.ask("ui_inspect", json!({ "role": "Button" }))?;
    let pile = f.id("pile")?;
    f.piled.set(false)?;
    let since = &before["observation"];
    let all = f.ask("ui_diff", json!({ "since": since }))?;
    assert_eq!(all["counts"], json!({ "appeared": 1, "disappeared": 2 }));
    let rest = json!({ "since": since, "ignore_ids": [pile] });
    let rest = f.ask("ui_diff", rest)?;
    assert_eq!(rest["counts"], json!({ "appeared": 1 }), "{rest}");
    Ok(())
}

/// A path that would fill the answer is left out, since a part of it is none.
#[test]
fn a_path_without_end_is_not_told() -> Checked {
    let mut f = Fixture::new()?;
    let found = f.ask("ui_inspect", json!({ "name": "Far", "paths": true }))?;
    let found = &found["components"][0];
    assert_eq!(found["path_too_long"], true, "{found}");
    assert!(found.get("path").is_none());
    assert!(found.to_string().len() < 2000);
    let untold = f.ask("ui_inspect", json!({ "name": "Far" }))?;
    assert!(untold["components"][0].get("path_too_long").is_none());
    Ok(())
}
