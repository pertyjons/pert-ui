//! `ui_wait` and `ui_hit_test` as a client meets them, over timers, background
//! work, surfaces and windows.
use pert_ui::{Capacity, Viewport, component::*, host::HostIntegration, prelude::*, windowing::*};
use pert_ui_mcp::{
    HostKind, ToolCall, ToolError, ToolGrants, ToolHost, ToolOptions, ToolSession, run_headless,
};
use serde_json::{Value, json};
use std::cell::Cell;
use std::time::{Duration, Instant};

type Checked<T = ()> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// Counts up once per `every`, as a clock or a meter does, until `end`.
struct Ticker {
    name: &'static str,
    every: Duration,
    end: u32,
    count: u32,
}
impl Component for Ticker {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        if self.count < self.end {
            self.count += 1;
            cx.wake_after(self.every)?;
        }
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::from([40, 20]))
    }
    fn inspect(&self) -> ComponentDetails {
        let value = SemanticValue::Number {
            value: f64::from(self.count),
            minimum: None,
            maximum: None,
        };
        ComponentDetails {
            semantics: Some(
                Semantics::new(SemanticRole::Readout)
                    .name(self.name)
                    .value(value),
            ),
            ..ComponentDetails::default()
        }
    }
}

fn runtime() -> Checked<Runtime> {
    let ui = Runtime::with_fonts(FontSource::fixed(
        FontData::from_static(pert_ui_noto::SANS),
        FontData::from_static(pert_ui_noto::SANS_MONO),
    )?);
    ui.set_viewport(Viewport::new(400.0, 300.0, 1.0)?)?;
    Ok(ui)
}

fn attach(ui: &mut Runtime) -> Checked<ToolHost> {
    ui.flush(ui.now())?;
    let options = ToolOptions::new("Test", HostKind::Headless)
        .grants(ToolGrants::new().images(true).input(true));
    Ok(ToolHost::attach(ui, options)?)
}

/// Runs the interface while `tool` uses it from another thread.
fn with_tool(
    ui: &mut Runtime,
    tool: impl FnOnce(&ToolSession) -> Checked + Send + 'static,
) -> Checked {
    let host = attach(ui)?;
    let client = host.client();
    let thread = std::thread::spawn(move || {
        let grants = client.grants();
        let result = client.open_session(grants).map(|session| {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| tool(&session)))
        });
        client.request_close()?;
        match result? {
            Ok(result) => result,
            Err(_) => Err("the tool panicked".into()),
        }
    });
    run_headless(ui, &host)?;
    thread.join().map_err(|_| "the thread panicked")?
}

fn ask(session: &ToolSession, tool: &str, arguments: Value) -> Checked<Value> {
    Ok(session.call(tool, arguments).wait()?.structured)
}

fn id(session: &ToolSession, key: &str) -> Checked<Value> {
    let found = ask(session, "ui_inspect", json!({ "key": key }))?;
    assert_eq!(found["matched"], 1, "{key}");
    Ok(found["components"][0]["id"].clone())
}

/// Answers `call` by flushing by hand.
fn answer(ui: &mut Runtime, mut call: ToolCall) -> Checked<Result<Value, ToolError>> {
    loop {
        ui.flush_windows(ui.now())?;
        if let Some(result) = call.try_result() {
            return Ok(result.map(|output| output.structured));
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// The bar shows its help itself, for the row under the pointer.
#[test]
fn help_for_a_drawn_row_is_a_tooltip() -> Checked {
    let mut ui = runtime()?;
    let panel = Element::new("panel", Label::new("Nothing yet"));
    let render = ToolWindow::new("render", "Render", panel).icon(Icon::Save);
    let layout = ToolWindowLayout::new(Element::new("editor", Label::new("Song"))).window(render);
    ui.mount_tree(Element::new("page", layout))?;
    with_tool(&mut ui, |session| {
        let bar = json!({ "role": "Toolbar", "name": "Left tool windows" });
        let bar = ask(session, "ui_inspect", bar)?["components"][0]["id"].clone();
        let hover = json!({ "do": "hover", "id": bar, "item_name": "Render" });
        ask(session, "ui_input", json!({ "steps": [hover] }))?;
        let help = json!({ "role": "Tooltip", "name": "Render", "within": bar });
        let shown = ask(session, "ui_wait", help)?;
        assert_eq!(shown["met"], true, "{shown}");
        let away = json!([{ "do": "key", "key": "Escape" }]);
        ask(session, "ui_input", json!({ "steps": away }))?;
        let gone = json!({ "role": "Tooltip", "name": "Render", "until": "absent" });
        assert_eq!(ask(session, "ui_wait", gone)?["met"], true);
        Ok(())
    })
}

/// What the help says is known without a look at what is inside it.
#[test]
fn help_around_a_button_tells_what_it_says() -> Checked {
    let mut ui = runtime()?;
    let save = Element::new("save", Button::new("Save", |_| Ok(())));
    let tip = Element::new("tip", Tooltip::new(save, "Writes the song"));
    ui.mount_tree(Element::new("page", Column::new([tip])))?;
    with_tool(&mut ui, |session| {
        let help = json!({ "role": "Tooltip", "name": "Writes the song" });
        assert_eq!(ask(session, "ui_inspect", help.clone())?["matched"], 0);
        // It is there while it is closed, and does not say what is not shown.
        let closed = json!({ "role": "Tooltip", "hidden": true });
        let closed = ask(session, "ui_inspect", closed)?["components"][0].take();
        assert_eq!(closed["expanded"], false, "{closed}");
        assert_eq!(closed.get("name"), None, "{closed}");
        let hover = json!({ "do": "hover", "id": id(session, "save")? });
        ask(session, "ui_input", json!({ "steps": [hover] }))?;
        let shown = ask(session, "ui_wait", help)?;
        assert_eq!(shown["met"], true, "{shown}");
        assert_eq!(shown["matched"], 1);
        Ok(())
    })
}

/// A press on a drawn row that opens or closes something changes the bar.
#[test]
fn a_change_in_a_drawn_row_is_a_change() -> Checked {
    let mut ui = runtime()?;
    let panel = Element::new("panel", Label::new("Nothing yet"));
    let render = ToolWindow::new("render", "Render", panel).icon(Icon::Save);
    let layout = ToolWindowLayout::new(Element::new("editor", Label::new("Song"))).window(render);
    ui.mount_tree(Element::new("page", layout))?;
    with_tool(&mut ui, |session| {
        let bar = json!({ "role": "Toolbar", "name": "Left tool windows" });
        let bar = ask(session, "ui_inspect", bar)?["components"][0]["id"].clone();
        for (step, changed) in [("hover", false), ("click", true)] {
            let step = json!({ "do": step, "id": bar, "item_name": "Render" });
            let answer = ask(session, "ui_input", json!({ "steps": [step] }))?;
            assert_eq!(answer["steps"][0]["target_changed"], changed, "{answer}");
        }
        Ok(())
    })
}

/// Conceals its rows, but does not know that they are told of. One is another
/// each time that somebody looks.
#[derive(Default)]
struct Vault(Cell<u32>);
impl Component for Vault {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::from([80, 20]))
    }
    fn inspect(&self) -> ComponentDetails {
        let vault = Semantics::new(SemanticRole::ListBox).name("Vault");
        let mut row = SemanticItem::new("secret one");
        row.bounds = Some([0.0, 0.0, 80.0, 20.0]);
        self.0.update(|looks| looks + 1);
        let other = SemanticItem::new(format!("secret {}", self.0.get()));
        ComponentDetails {
            semantics: Some(vault.protected(true).items([row, other])),
            ..ComponentDetails::default()
        }
    }
}

/// A row that can be used and one that cannot, which a click takes away.
struct Exports(Signal<bool>);
impl Component for Exports {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        cx.read(&self.0.read_only()).map(drop)
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::from([80, 20]))
    }
    fn pointer_input(
        &mut self,
        _: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        if event.kind() == PointerKind::Press(PointerButton::Primary) {
            self.0.set(false)?;
            return Ok(InputOutcome::Handled);
        }
        Ok(InputOutcome::Ignored)
    }
    fn inspect(&self) -> ComponentDetails {
        let mut rows = vec![SemanticItem::new("Export audio")];
        if self.0.get().is_ok_and(|video| video) {
            rows.push(SemanticItem::new("Export video").disabled(true));
        }
        let menu = Semantics::new(SemanticRole::ListBox).name("Files");
        ComponentDetails {
            semantics: Some(menu.actions([SemanticAction::Activate]).items(rows)),
            ..ComponentDetails::default()
        }
    }
}

/// Rows that one component draws are found by their names, with the component.
#[test]
fn a_drawn_row_is_found_by_its_name() -> Checked {
    let mut ui = runtime()?;
    let (scale, exporting) = (ui.signal(1), ui.signal(true));
    let sizes = SegmentedControl::new(
        scale.clone(),
        [
            Choice::new(1, "Small"),
            Choice::new(2, "Medium").disabled(),
            Choice::new(3, "Large"),
        ],
    )?;
    let page = Column::new([
        Element::new("size", sizes).with_label("Size"),
        Element::new("medium", Button::new("Medium well", |_| Ok(()))),
        Element::new("vault", Vault::default()),
        Element::new("menu", Exports(exporting.clone())),
    ]);
    ui.mount_tree(Element::new("page", page))?;
    with_tool(&mut ui, |session| {
        let found = ask(session, "ui_inspect", json!({ "name_contains": "MEDIUM" }))?;
        let names = |found: &Value| -> Vec<Value> {
            let components = found["components"].as_array().into_iter().flatten();
            components
                .map(|component| component["name"].clone())
                .collect()
        };
        assert_eq!(names(&found), ["Size", "Medium well"], "{found}");
        let row = json!([{ "index": 1, "name": "Medium", "disabled": true }]);
        assert_eq!(found["components"][0]["matching_items"], row);
        assert_eq!(found["components"][1].get("matching_items"), None);
        // Its own name says nothing about its rows.
        let own = ask(session, "ui_inspect", json!({ "name_contains": "size" }))?;
        assert_eq!(own["components"][0].get("matching_items"), None, "{own}");

        // What is found by a row is enabled when the row is.
        let wait = |part: &str, enabled: bool| {
            let within = json!({ "name_contains": part, "enabled": enabled, "timeout_ms": 60 });
            let answer = ask(session, "ui_wait", within)?;
            assert_eq!(answer["met"], true, "{part} {enabled}: {answer}");
            Checked::Ok(answer)
        };
        assert_eq!(names(&wait("medium", true)?), ["Medium well"]);
        assert_eq!(names(&wait("medium", false)?), ["Size"]);
        let large = wait("large", true)?;
        assert_eq!(large["components"][0]["matching_items"][0]["index"], 2);

        // One row of several is enough, for either state.
        for enabled in [true, false] {
            assert_eq!(names(&wait("export", enabled)?), ["Files"]);
        }
        let menu = &wait("export", true)?["components"][0]["id"];
        let gone = json!({ "name_contains": "export video", "until": "absent" });
        let there = json!({ "name_contains": "export video", "until": "absent", "timeout_ms": 30 });
        assert_eq!(ask(session, "ui_wait", there)?["met"], false);
        let click = json!({ "steps": [{ "do": "click", "id": menu }] });
        ask(session, "ui_input", click)?;
        assert_eq!(ask(session, "ui_wait", gone)?["met"], true);
        // An exact name is a component's own.
        let exact = ask(session, "ui_inspect", json!({ "name": "Large" }))?;
        assert_eq!(exact["matched"], 0);

        // What is concealed is neither found nor told.
        let secret = json!({ "name_contains": "secret" });
        assert_eq!(ask(session, "ui_inspect", secret)?["matched"], 0);
        for part in ["vault", ""] {
            let all = json!({ "name_contains": part, "items": true });
            let all = ask(session, "ui_inspect", all)?;
            assert!(names(&all).contains(&json!("Vault")), "{all}");
            assert!(!all.to_string().contains("secret"), "{all}");
        }

        // Pointing at a row does not tell whether it is there either, nor does a
        // step that one of them has changed.
        let vault = ask(session, "ui_inspect", json!({ "name": "Vault" }))?;
        let vault = &vault["components"][0]["id"];
        let hover = json!([{ "do": "hover", "id": vault }]);
        let hover = ask(session, "ui_input", json!({ "steps": hover }))?;
        assert_eq!(hover["steps"][0]["target_changed"], false, "{hover}");
        for row in [
            json!({ "id": vault, "item_name": "secret one" }),
            json!({ "id": vault, "item_name": "secret two" }),
            json!({ "id": vault, "item": 0 }),
        ] {
            let hit = session.call("ui_hit_test", row.clone()).wait();
            assert_eq!(
                hit.map_err(|error| error.code()).err(),
                Some("no_such_item")
            );
            let mut step = row;
            step["do"] = "hover".into();
            let hover = session.call("ui_input", json!({ "steps": [step] })).wait();
            assert_eq!(
                hover.map_err(|error| error.code()).err(),
                Some("no_such_item")
            );
        }

        // Nor does waiting tell that a row has changed.
        let calm = json!({ "name": "Vault", "until": "settled", "quiet_ms": 50 });
        assert_eq!(ask(session, "ui_wait", calm)?["met"], true);

        // A comparison looks at the rows that were asked for.
        let since = ask(session, "ui_inspect", json!({ "name_contains": "large" }))?;
        let press = json!([{ "do": "click", "id": found["components"][0]["id"],
            "item_name": "Large" }]);
        ask(session, "ui_input", json!({ "steps": press }))?;
        let since = &since["observation"];
        let changed = json!({ "since": since, "ignore": ["value", "focused"] });
        let changed = ask(session, "ui_diff", changed)?;
        let rows = &changed["changes"][0]["fields"]["matching_items"];
        assert_eq!(rows["to"][0]["selected"], true, "{changed}");
        let ignored = json!({ "since": since, "ignore": ["value", "focused", "items"] });
        assert_eq!(ask(session, "ui_diff", ignored)?["same"], true);
        Ok(())
    })
}

/// A timer runs on the host's clock while a wait looks on, and a meter that
/// never rests does not keep a wait for something else from ending.
#[test]
fn a_wait_follows_a_timer_beside_a_live_meter() -> Checked {
    let mut ui = runtime()?;
    let ticker = |name, every, end| Ticker {
        name,
        every: Duration::from_millis(every),
        end,
        count: 0,
    };
    let short = Column::new([Element::new("count", ticker("Count", 40, 6))]);
    ui.mount_tree(Element::new(
        "page",
        Column::new([
            Element::new("short", short),
            Element::new("meter", ticker("Meter", 5, u32::MAX)),
        ]),
    ))?;
    with_tool(&mut ui, |session| {
        let six = json!({ "name": "Count", "value": 6 });
        let counted = ask(session, "ui_wait", six)?;
        assert_eq!(counted["met"], true);
        assert_eq!(counted["components"][0]["value"]["number"], 6.0);

        let short = id(session, "short")?;
        let calm = json!({ "until": "settled", "within": short, "quiet_ms": 100 });
        let calm = ask(session, "ui_wait", calm)?;
        assert_eq!(calm["met"], true);
        assert!(calm["waited_ms"].as_u64() >= Some(100), "{calm}");

        let busy = json!({
            "until": "settled", "name": "Meter", "quiet_ms": 100, "timeout_ms": 300,
        });
        let busy = ask(session, "ui_wait", busy)?;
        assert_eq!(busy["met"], false);
        assert!(busy["waited_ms"].as_u64() >= Some(300), "{busy}");
        assert_eq!(busy["matched"], 1);
        Ok(())
    })
}

/// A result from another thread arrives through the application's mailbox.
#[test]
fn a_wait_ends_with_a_background_result() -> Checked {
    let mut ui = runtime()?;
    let (ready, open) = (ui.signal(true), ui.signal(false));
    let result = ui.signal("Nothing yet".to_owned());
    let (done, idle) = (result.clone(), ready.clone());
    let mailbox = ui.mailbox(Capacity::new(1)?, move |_, text: String| {
        done.set(text)?;
        idle.set(true)
    })?;
    let (go, wait) = std::sync::mpsc::channel::<()>();
    let start = {
        let (sender, ready) = (mailbox.sender(), ready.clone());
        let wait = std::cell::RefCell::new(Some(wait));
        move |_: &mut EventContext| {
            ready.set(false)?;
            let (sender, wait) = (sender.clone(), wait.take());
            // Counts until the test has seen that it does.
            std::thread::spawn(move || {
                wait.map(|wait| wait.recv());
                sender.send("42 files".to_owned())
            });
            Ok(())
        }
    };
    let menu = open.clone();
    let page = Column::new([
        Element::new("start", Button::new("Count", start).enabled(ready)),
        Element::new("result", Label::new(result.read_only())),
        Element::new(
            "more",
            Popover::new(
                open,
                Element::new("open", Button::new("More", move |_| menu.set(true))),
                Element::new("details", Label::new("Details")),
            ),
        ),
    ]);
    ui.mount_tree(Element::new("page", page))?;
    with_tool(&mut ui, move |session| {
        let click = |key: &str| {
            let steps = json!([{ "do": "click", "id": id(session, key)? }]);
            ask(session, "ui_input", json!({ "steps": steps }))
        };
        click("start")?;
        let disabled = json!({ "key": "start", "enabled": false });
        assert_eq!(ask(session, "ui_wait", disabled)?["met"], true);
        let counted = session.call("ui_wait", json!({ "name": "42 files" }));
        std::thread::sleep(Duration::from_millis(50));
        drop(go);
        let counted = counted.wait()?.structured;
        assert_eq!(
            (&counted["met"], &counted["matched"]),
            (&json!(true), &json!(1))
        );
        let enabled = json!({ "key": "start", "enabled": true });
        assert_eq!(ask(session, "ui_wait", enabled)?["met"], true);

        // A popover that opens is present, and one that closes is absent.
        let details = |until: &str| json!({ "name": "Details", "until": until });
        assert_eq!(ask(session, "ui_wait", details("absent"))?["met"], true);
        click("more")?;
        assert_eq!(ask(session, "ui_wait", details("present"))?["met"], true);
        let escape = json!({ "steps": [{ "do": "key", "key": "Escape" }] });
        ask(session, "ui_input", escape)?;
        assert_eq!(ask(session, "ui_wait", details("absent"))?["met"], true);

        let everything = session.call("ui_wait", json!({ "until": "settled" }));
        assert!(matches!(
            everything.wait(),
            Err(ToolError::InvalidArguments(_))
        ));
        Ok(())
    })
}

/// A client that leaves, or gives up, ends its wait at once.
#[test]
fn a_wait_ends_with_its_call_or_its_session() -> Checked {
    let mut ui = runtime()?;
    ui.mount_tree(Element::new("page", Label::new("Page")))?;
    with_tool(&mut ui, |session| {
        let never = json!({ "name": "Never", "timeout_ms": 50_000 });
        let started = Instant::now();
        let calls: Vec<_> = (0..ToolHost::MAX_CALLS)
            .map(|_| session.call("ui_wait", never.clone()))
            .collect();
        assert_eq!(
            session.call("ui_info", Value::Null).wait(),
            Err(ToolError::Busy)
        );
        let mut calls = calls.into_iter();
        for call in calls.by_ref().take(ToolHost::MAX_CALLS - 1) {
            call.cancel();
            assert_eq!(call.wait(), Err(ToolError::Cancelled));
        }
        // Their threads end as well, and make room.
        while session.call("ui_info", Value::Null).wait() == Err(ToolError::Busy) {
            assert!(started.elapsed() < Duration::from_secs(10));
            std::thread::yield_now();
        }
        session.close();
        let last = calls.next().ok_or("no call is left")?;
        assert_eq!(last.wait(), Err(ToolError::Closed));
        assert!(started.elapsed() < Duration::from_secs(10));
        Ok(())
    })
}

/// What a hidden window shows is not present, and can be again.
#[test]
fn a_wait_sees_that_a_window_is_hidden() -> Checked {
    let mut ui = runtime()?;
    let label = ui.signal("Before".to_owned());
    ui.mount_tree(Element::new("page", Label::new(label.read_only())))?;
    let host = attach(&mut ui)?;
    let session = host.client().open_session(ToolGrants::new())?;
    ui.set_window_visible(false)?;
    label.set("After".to_owned())?;
    let after = || json!({ "name": "After", "timeout_ms": 50 });
    let hidden = answer(&mut ui, session.call("ui_wait", after()))??;
    assert_eq!(hidden["met"], false, "{hidden}");
    let point = json!({ "point": [5, 5] });
    let hit = answer(&mut ui, session.call("ui_hit_test", point))??;
    assert_eq!(hit["reaches"], "nothing");
    ui.set_window_visible(true)?;
    let shown = answer(&mut ui, session.call("ui_wait", after()))??;
    assert_eq!(shown["met"], true, "{shown}");
    Ok(())
}

/// The names that a hit test lists.
fn names(hit: &Value) -> Vec<&str> {
    let path = hit["path"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    path.iter()
        .filter_map(|part| part["name"].as_str())
        .collect()
}

#[test]
fn a_hit_test_tells_what_is_in_the_way() -> Checked {
    let mut ui = runtime()?;
    let dialog = DialogController::new(&ui);
    let menu = ui.signal(false);
    let items = vec![MenuItem::new("copy", "Copy", |_| Ok(()))];
    let page = Column::new([
        Element::new("save", Button::new("Save", |_| Ok(()))),
        Element::new("menu", Menu::with_state(menu.clone(), "Edit", items)?),
    ]);
    let page = Element::new("page", Group::new(Element::new("column", page))).with_label("Page");
    let question = Element::new("question", Label::new("Continue?"));
    let root = Dialog::new(dialog.clone(), page, question);
    ui.mount_tree(Element::new("main", root).with_label("Confirm"))?;
    let host = attach(&mut ui)?;
    let session = host.client().open_session(ToolGrants::new())?;
    let hit =
        |ui: &mut Runtime, arguments: Value| answer(ui, session.call("ui_hit_test", arguments));
    let found = ui.inspect().components;
    let save = found.iter().find(|component| component.key == "save");
    let save = save.ok_or("no button")?.id;
    let aim = json!({ "id": save });

    let free = hit(&mut ui, aim.clone())??;
    assert_eq!(
        (&free["reaches"], &free["reaches_target"]),
        (&json!("component"), &json!(true))
    );
    assert_eq!(names(&free), ["Save", "Page", "Confirm"]);
    // The same place by its coordinates.
    let point = hit(&mut ui, json!({ "point": free["point"] }))??;
    assert_eq!(point["path"], free["path"]);
    assert!(point.get("reaches_target").is_none());
    let outside = hit(&mut ui, json!({ "point": [5000, 5] }))??;
    assert_eq!(outside["reaches"], "nothing");

    menu.set(true)?;
    let dismisses = hit(&mut ui, aim.clone())??;
    assert_eq!(dismisses["reaches"], "dismisses");
    assert_eq!(dismisses["reaches_target"], false);
    menu.set(false)?;
    dialog.open()?;
    let blocked = hit(&mut ui, aim)??;
    assert_eq!(
        (&blocked["reaches"], &blocked["blocks"]),
        (&json!("blocked"), &json!("window"))
    );
    assert_eq!(names(&blocked), ["Confirm"]);

    let gone = hit(&mut ui, json!({ "id": 999_999 }))?;
    assert_eq!(gone.map_err(|error| error.code()), Err("gone"));
    for wrong in [
        json!({}),
        json!({ "id": 1, "point": [0, 0] }),
        json!({ "id": 1, "window": 1 }),
        json!({ "point": [0] }),
    ] {
        let refused = hit(&mut ui, wrong)?;
        assert!(matches!(refused, Err(ToolError::InvalidArguments(_))));
    }
    Ok(())
}

/// Every tool finds its way to a second window, and the application's own
/// choice of window stays.
#[test]
fn tools_reach_a_detached_window() -> Checked {
    let mut ui = runtime()?;
    let presses = ui.signal(0);
    let count = presses.clone();
    let press = Button::new("Press", move |_| count.update(|count| *count += 1));
    let tabs = Tabs::new([
        Tab::new("tool", "Tool", Element::new("press", press)),
        Tab::new("other", "Other", Element::new("label", Label::new("Other"))),
    ]);
    let root = ui.mount_tree(Element::new("tabs", tabs))?;
    let host = attach(&mut ui)?;
    let session = host.client().open_session(host.client().grants())?;
    let view = ui.children(&root)?[0].clone();
    let prepared = ui.prepare_detach(&view, NativeWindowOptions::new("Tool")?)?;
    let detached = ui.commit_detach(prepared)?;
    let main = ui.primary_window();
    ui.select_window(&main)?;

    let button = json!({ "role": "Button", "name": "Press", "window": detached.id() });
    let found = answer(&mut ui, session.call("ui_wait", button))??;
    assert_eq!(found["met"], true, "{found}");
    let id = &found["components"][0]["id"];
    let hit = answer(&mut ui, session.call("ui_hit_test", json!({ "id": id })))??;
    assert_eq!(
        (&hit["window"], &hit["reaches_target"]),
        (&json!(detached.id()), &json!(true))
    );
    let point = json!({ "point": hit["point"], "window": detached.id() });
    let same = answer(&mut ui, session.call("ui_hit_test", point))??;
    assert_eq!(same["path"], hit["path"]);
    let click = json!({ "steps": [{ "do": "click", "id": id }] });
    answer(&mut ui, session.call("ui_input", click))??;
    assert_eq!(presses.get()?, 1);
    assert_eq!(ui.current_window(), main);

    // The window goes away while a client still has its number.
    ui.redock(&detached)?;
    let point = json!({ "point": [5, 5], "window": detached.id() });
    let gone = answer(&mut ui, session.call("ui_hit_test", point))?;
    assert_eq!(gone.map_err(|error| error.code()), Err("gone"));
    Ok(())
}
