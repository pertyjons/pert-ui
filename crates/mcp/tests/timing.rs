//! `ui_clock` and `ui_resize`: what depends on time or size, looked at without
//! waiting and without a window.
use pert_ui::{ClickCounter, TextOverflow, UiZoom, Viewport, component::*, prelude::*};
use pert_ui_mcp::{
    HostKind, InputRefusal, ToolClient, ToolError, ToolGrants, ToolHost, ToolOptions, ToolSession,
    run_headless,
};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

type Checked<T = ()> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// Counts its updates every `every`, and shows how many clicks came together.
struct Probe {
    counter: ClickCounter,
    clicks: u32,
    every: Duration,
    updates: u32,
}
impl Component for Probe {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.updates += 1;
        cx.wake_after(self.every)
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::from([80, 20]))
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        match self.counter.press_event(cx, event) {
            Some(count) => self.clicks = count,
            None => return Ok(InputOutcome::Ignored),
        }
        Ok(InputOutcome::Handled)
    }
    fn inspect(&self) -> ComponentDetails {
        let value = SemanticValue::Text(format!("{} clicks", self.clicks));
        let semantics = Semantics::new(SemanticRole::Button)
            .name("Probe")
            .value(value);
        ComponentDetails {
            semantics: Some(semantics),
            properties: [(
                "updates".to_owned(),
                InspectValue::Number(self.updates.into()),
            )]
            .into(),
            ..ComponentDetails::default()
        }
    }
}

const EVERY: Duration = Duration::from_millis(100);

fn interface(zoom: f64) -> Checked<(Runtime, ToolHost)> {
    let mut ui = Runtime::with_fonts(FontSource::fixed(
        FontData::from_static(pert_ui_noto::SANS),
        FontData::from_static(pert_ui_noto::SANS_MONO),
    )?);
    ui.set_viewport(Viewport::new(400.0, 300.0, 1.0)?)?;
    ui.ui_settings().set_zoom(UiZoom::new(zoom)?)?;
    let save = Element::new("save", Button::new("Save", |_| Ok(())));
    let probe = Probe {
        counter: ClickCounter::new(),
        clicks: 0,
        every: EVERY,
        updates: 0,
    };
    let page = Column::new([
        Element::new("help", Tooltip::new(save, "Writes the file")),
        Element::new("probe", probe),
        Element::new(
            "fill",
            Label::new("Some words that need another line when it is narrow")
                .overflow(TextOverflow::Wrap),
        ),
    ]);
    let root = ui.mount_tree(Element::new("page", page))?;
    ui.flush(Duration::ZERO)?;
    let options = ToolOptions::new("Test", HostKind::Headless)
        .grants(ToolGrants::new().input(true).images(true))
        .call_timeout(Duration::from_secs(10));
    let host = ToolHost::attach(&mut ui, &root, options)?;
    Ok((ui, host))
}

struct CloseOnDrop(ToolClient);
impl Drop for CloseOnDrop {
    fn drop(&mut self) {
        // It may have closed already.
        let _ = self.0.request_close();
    }
}

fn with_client(zoom: f64, tool: impl FnOnce(&ToolClient) -> Checked + Send + 'static) -> Checked {
    let (mut ui, host) = interface(zoom)?;
    let client = host.client();
    let thread = std::thread::spawn(move || {
        let _close = CloseOnDrop(client.clone());
        // The first answer also shows that the loop runs.
        ask(&open(&client)?, "ui_info", Value::Null)?;
        tool(&client)
    });
    run_headless(&mut ui, &host)?;
    thread.join().map_err(|_| "the tool panicked")?
}

fn open(client: &ToolClient) -> Checked<ToolSession> {
    Ok(client.open_session(client.grants())?)
}

fn ask(session: &ToolSession, tool: &str, arguments: Value) -> Result<Value, ToolError> {
    Ok(session.call(tool, arguments).wait()?.structured)
}

fn probe(session: &ToolSession) -> Checked<Value> {
    let probe = json!({ "key": "probe", "properties": true, "geometry": true });
    Ok(ask(session, "ui_inspect", probe)?["components"][0].take())
}

fn input(session: &ToolSession, step: Value) -> Result<Value, ToolError> {
    ask(session, "ui_input", json!({ "steps": [step] }))
}

#[test]
fn a_tooltip_comes_when_its_time_has_passed() -> Checked {
    with_client(1.0, |client| {
        let session = open(client)?;
        assert_eq!(
            ask(&session, "ui_info", Value::Null)?["clock_paused"],
            false
        );
        let stopped = ask(&session, "ui_clock", json!({ "paused": true }))?;
        assert_eq!(stopped["paused"], true);
        assert_eq!(ask(&session, "ui_info", Value::Null)?["clock_paused"], true);
        let save = ask(
            &session,
            "ui_inspect",
            json!({ "role": "Button", "name": "Save" }),
        )?;
        input(
            &session,
            json!({ "do": "hover", "id": save["components"][0]["id"] }),
        )?;
        let shown = || {
            let help = ask(&session, "ui_inspect", json!({ "role": "Tooltip" }))?;
            Ok::<_, ToolError>(help["matched"] == 1)
        };
        // However long it takes, the clock stands still.
        std::thread::sleep(Duration::from_millis(30));
        let still = ask(&session, "ui_clock", Value::Null)?;
        assert_eq!(still["runtime_ms"], stopped["runtime_ms"]);
        ask(&session, "ui_clock", json!({ "advance_ms": 490 }))?;
        assert!(!shown()?);
        let on = ask(&session, "ui_clock", json!({ "advance_ms": 20 }))?;
        assert!(shown()?);
        let passed = |time: &Value| time["runtime_ms"].as_u64();
        assert_eq!(passed(&on), passed(&stopped).map(|time| time + 510));
        Ok(())
    })
}

#[test]
fn two_clicks_are_joined_by_the_clock() -> Checked {
    with_client(1.0, |client| {
        let session = open(client)?;
        ask(&session, "ui_clock", json!({ "paused": true }))?;
        let target = probe(&session)?["id"].take();
        let click = || input(&session, json!({ "do": "click", "id": target }));
        click()?;
        ask(&session, "ui_clock", json!({ "advance_ms": 300 }))?;
        let started = Instant::now();
        let soon = click();
        let Err(ToolError::InputRefused {
            refusal: InputRefusal::TooSoon { wait },
            ..
        }) = soon
        else {
            return Err(format!("not refused: {soon:?}").into());
        };
        assert!(started.elapsed() < Duration::from_secs(5));
        let wait = u64::try_from(wait.as_millis())?;
        assert!((200..=201).contains(&wait), "{wait}");
        ask(&session, "ui_clock", json!({ "advance_ms": wait }))?;
        assert_eq!(click()?["target"]["value"], "1 clicks");
        ask(&session, "ui_clock", json!({ "advance_ms": 501 }))?;
        let double = input(&session, json!({ "do": "click", "id": target, "count": 2 }))?;
        assert_eq!(double["target"]["value"], "2 clicks");
        Ok(())
    })
}

/// Everything that is due on the way happens at its time, not once at the end.
#[test]
fn time_passes_through_every_deadline() -> Checked {
    with_client(1.0, |client| {
        let session = open(client)?;
        ask(&session, "ui_clock", json!({ "paused": true }))?;
        let updates = || {
            let probe = probe(&session)?;
            probe["properties"]["updates"]
                .as_f64()
                .ok_or_else(|| "none".into())
        };
        let before: Checked<f64> = updates();
        let started = Instant::now();
        let minute = ask(&session, "ui_clock", json!({ "advance_ms": 60_000 }))?;
        assert_eq!(
            (&minute["advanced_ms"], &minute["complete"]),
            (&json!(60_000), &json!(true))
        );
        assert!(started.elapsed() < Duration::from_secs(10));
        assert_eq!(updates()? - before?, 600.0);
        for wrong in [
            json!({ "advance_ms": 600_001 }),
            json!({ "advance_ms": -1 }),
        ] {
            let refused = ask(&session, "ui_clock", wrong);
            assert!(matches!(refused, Err(ToolError::InvalidArguments(_))));
        }
        Ok(())
    })
}

#[test]
fn a_stopped_clock_runs_again_when_its_client_leaves() -> Checked {
    with_client(1.0, |client| {
        let (session, other) = (open(client)?, open(client)?);
        ask(&session, "ui_clock", json!({ "paused": true }))?;
        // One that did not stop it changes nothing by leaving.
        open(client)?.close();
        assert_eq!(ask(&other, "ui_clock", Value::Null)?["paused"], true);
        let before = ask(&other, "ui_clock", Value::Null)?["runtime_ms"].as_u64();
        session.close();
        let started = Instant::now();
        while ask(&other, "ui_clock", Value::Null)?["paused"] == true {
            assert!(started.elapsed() < Duration::from_secs(5));
        }
        std::thread::sleep(Duration::from_millis(20));
        let after = ask(&other, "ui_clock", Value::Null)?["runtime_ms"].as_u64();
        assert!(after > before, "{after:?} {before:?}");
        // Without a stop, the clock only jumps.
        let jumped = ask(&other, "ui_clock", json!({ "advance_ms": 5000 }))?;
        assert_eq!(jumped["paused"], false);
        assert!(jumped["runtime_ms"].as_u64() >= after.map(|after| after + 5000));
        // The application still closes with a stopped clock.
        ask(&other, "ui_clock", json!({ "paused": true }))?;
        Ok(())
    })
}

#[test]
fn layout_follows_the_size_and_the_scale() -> Checked {
    with_client(1.25, |client| {
        let session = open(client)?;
        let height = || {
            let fill = json!({ "key": "fill", "geometry": true });
            let fill = ask(&session, "ui_inspect", fill)?;
            Checked::Ok(
                fill["components"][0]["bounds"][3]
                    .as_f64()
                    .ok_or("no bounds")?,
            )
        };
        let size = || {
            let image = ask(&session, "ui_capture", Value::Null)?;
            Checked::Ok((
                image["image"]["width"].as_u64(),
                image["image"]["height"].as_u64(),
            ))
        };
        let wide = height()?;
        assert_eq!(size()?, (Some(400), Some(300)));
        // The window keeps its size on the desk and gets finer pixels.
        let finer = ask(&session, "ui_resize", json!({ "scale": 2 }))?;
        assert_eq!(
            (&finer["width"], &finer["height"]),
            (&json!(320.0), &json!(240.0))
        );
        assert_eq!(finer["scale"], 2.5);
        assert_eq!(size()?, (Some(800), Some(600)));
        assert!((height()? - wide).abs() < 1.0);
        ask(&session, "ui_resize", json!({ "width": 150 }))?;
        assert_eq!(size()?, (Some(300), Some(600)));
        assert!(height()? > wide * 1.4, "it has another line");
        for wrong in [json!({}), json!({ "width": 0 }), json!({ "scale": 100 })] {
            let refused = ask(&session, "ui_resize", wrong);
            assert!(matches!(refused, Err(ToolError::InvalidArguments(_))));
        }
        Ok(())
    })
}

/// Another loop has a clock and a size of its own, and so has a window.
#[test]
fn only_the_headless_loop_takes_orders() -> Checked {
    let (_ui, host) = interface(1.0)?;
    let session = open(&host.client())?;
    for (tool, arguments) in [
        ("ui_clock", json!({ "paused": true })),
        ("ui_resize", json!({ "width": 100 })),
    ] {
        assert_eq!(ask(&session, tool, arguments), Err(ToolError::Unsupported));
    }
    let reading = host.client().open_session(ToolGrants::new())?;
    let refused = ask(&reading, "ui_clock", Value::Null);
    assert_eq!(refused, Err(ToolError::UnknownTool));
    Ok(())
}
