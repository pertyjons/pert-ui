//! `ui_input` as a client meets it: what it does, what it refuses, and that
//! nothing happens late or stays held.
use pert_ui::{
    ApplicationError, ClickCounter, InlineInteger, InlineSlider, Viewport, component::*,
    host::HostIntegration, parameter::*, prelude::*,
};
use pert_ui_mcp::{
    HostKind, InputRefusal, ToolCall, ToolClient, ToolError, ToolGrants, ToolHost, ToolOptions,
    ToolSession, run_headless,
};
use serde_json::{Value, json};
use std::time::Duration;

type Checked<T = ()> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// Shows the number of presses that the latest one was counted as.
struct Clicks {
    counter: ClickCounter,
    latest: Signal<u32>,
}
impl Component for Clicks {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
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
            Some(count) => self.latest.set(count).map(|()| InputOutcome::Handled),
            None => Ok(InputOutcome::Ignored),
        }
    }
    fn inspect(&self) -> ComponentDetails {
        ComponentDetails {
            semantics: Some(Semantics::new(SemanticRole::Button).name("Clicks")),
            ..ComponentDetails::default()
        }
    }
}

/// The interface under test and the application's side of it.
struct Fixture {
    ui: Runtime,
    level: Parameter<f32>,
    saves: Signal<u32>,
    clicks: Signal<u32>,
    text: Signal<String>,
    generation: Signal<u32>,
    dialog: DialogController,
    _host: ParameterHost<f32>,
}

impl Fixture {
    fn new() -> Checked<Self> {
        let mut ui = Runtime::with_fonts(FontSource::fixed(
            FontData::from_static(pert_ui_noto::SANS),
            FontData::from_static(pert_ui_noto::SANS_MONO),
        )?);
        ui.set_viewport(Viewport::new(400.0, 400.0, 1.0)?)?;
        let (level, host) = ui.parameter(
            ParameterId::new(1, 1, "level")?,
            ParameterSpec::new("Level", 0.0_f32, 1.0, 0.5)?,
        )?;
        let (saves, clicks, generation) = (ui.signal(0), ui.signal(0), ui.signal(0));
        let text = ui.signal("old".to_owned());
        let mode = ui.signal(0);
        let count = saves.clone();
        let save = Button::new("Save", move |_| count.update(|saves| *saves += 1));
        let broken = Button::new("Broken", |_| {
            Err(ApplicationError::from("the disk is full").into())
        });
        let slow = Button::new("Slow", |_| {
            std::thread::sleep(Duration::from_millis(300));
            Ok(())
        });
        let counter = ClickCounter::new();
        let latest = clicks.clone();
        let dialog = DialogController::new(&ui);
        let page = Column::new([
            Element::new("level", Slider::new(level.clone())),
            Element::new("save", save),
            Element::new("clicks", Clicks { counter, latest }),
            Element::new("broken", broken),
            Element::new("slow", slow),
            Element::new("text", TextField::new(text.clone())).with_label("Title"),
            Element::new("locked", Button::new("Locked", |_| Ok(())).enabled(false)),
            Element::new(
                "mode",
                Select::new(
                    &ui,
                    mode,
                    [
                        Choice::new(0, "Slowly"),
                        Choice::new(1, "Fast"),
                        Choice::new(2, "Never").disabled(),
                    ],
                )?,
            ),
            Element::new(
                "replaced",
                // Leaving a key out and describing it again mounts it anew.
                Dynamic::new(generation.read_only(), |_, generation| {
                    let key = if generation % 2 == 0 { "item" } else { "other" };
                    Element::new(key, Button::new("Item", |_| Ok(())))
                }),
            ),
            Element::new(
                "space",
                Container::new(Element::new("note", Label::new("Note")))
                    .preferred_size(Size::new(100.0, 600.0)?),
            ),
            Element::new("below", Button::new("Below", |_| Ok(()))),
        ]);
        let page = Dialog::new(
            dialog.clone(),
            Element::new("scroll", ScrollArea::new(Element::new("page", page))),
            Element::new("question", Label::new("Continue?")),
        );
        ui.mount_tree(Element::new("main", page))?;
        ui.flush(Duration::ZERO)?;
        Ok(Self {
            ui,
            level,
            saves,
            clicks,
            text,
            generation,
            dialog,
            _host: host,
        })
    }

    fn attach(&mut self, timeout: Duration) -> Checked<ToolHost> {
        let options = ToolOptions::new("Test", HostKind::Headless)
            .grants(ToolGrants::new().images(true).input(true))
            .call_timeout(timeout);
        Ok(ToolHost::attach(&mut self.ui, options)?)
    }

    /// Runs the interface while `tool` uses a session on another thread.
    fn with_tool<T: Send + 'static>(
        &mut self,
        tool: impl FnOnce(&ToolSession) -> Checked<T> + Send + 'static,
    ) -> Checked<T> {
        let host = self.attach(Duration::from_secs(20))?;
        let client = host.client();
        let thread = std::thread::spawn(move || {
            // Also when the tool panics, or the interface would run for ever.
            let _close = CloseOnDrop(client.clone());
            open(&client).and_then(|session| tool(&session))
        });
        let ran = run_headless(&mut self.ui, &host);
        let result = thread.join().map_err(|_| "the tool panicked")?;
        // A tool that expected an application error has read it itself.
        if let Err(error) = ran
            && !error.to_string().contains("the disk is full")
        {
            return Err(error.into());
        }
        result
    }

    /// Answers `call` by flushing by hand.
    fn answer(&mut self, mut call: ToolCall) -> Checked<Result<Value, ToolError>> {
        loop {
            self.ui.flush(self.ui.now())?;
            if let Some(result) = call.try_result() {
                return Ok(result.map(|output| output.structured));
            }
            std::thread::sleep(Duration::from_micros(200));
        }
    }

    /// Starts a call when no other is sending input, and returns once its step
    /// waits for the interface.
    fn on_its_way(&mut self, call: impl Fn() -> ToolCall) -> Checked<ToolCall> {
        let started = std::time::Instant::now();
        loop {
            let mut call = call();
            // A request that waits makes a flush due.
            while self.ui.application_deadline().is_none() {
                match call.try_result() {
                    // The thread of an earlier call may still be on its way out.
                    Some(Err(ToolError::InputInUse)) => break,
                    Some(other) => return Err(format!("answered: {other:?}").into()),
                    None => std::thread::yield_now(),
                }
                assert!(started.elapsed() < Duration::from_secs(10));
            }
            if self.ui.application_deadline().is_some() {
                return Ok(call);
            }
        }
    }

    fn assert_neutral(&self) {
        let state = self.ui.interaction_state();
        assert!(!state.pointer_captured && !state.pointer_buttons_claimed && !state.dragging);
        assert_eq!(self.ui.keyboard().pressed().count(), 0);
        assert_eq!(self.ui.keyboard().modifiers(), Modifiers::default());
    }
}

struct CloseOnDrop(ToolClient);
impl Drop for CloseOnDrop {
    fn drop(&mut self) {
        // It may have closed already.
        let _ = self.0.request_close();
    }
}

fn open(client: &ToolClient) -> Checked<ToolSession> {
    Ok(client.open_session(ToolGrants::new().images(true).input(true))?)
}

/// The one component with this role and name.
fn find(session: &ToolSession, role: &str, name: Option<&str>) -> Checked<Value> {
    let arguments = json!({ "role": role, "name": name, "items": true });
    let mut found = session.call("ui_inspect", arguments).wait()?.structured;
    assert_eq!(found["matched"], 1, "{role} {name:?}");
    Ok(found["components"][0].take())
}

fn id(session: &ToolSession, role: &str, name: &str) -> Checked<Value> {
    Ok(find(session, role, Some(name))?["id"].take())
}

fn input(session: &ToolSession, steps: Value) -> Result<Value, ToolError> {
    let answer = session.call("ui_input", json!({ "steps": steps })).wait()?;
    Ok(answer.structured)
}

fn refusal(result: Result<Value, ToolError>) -> Checked<(usize, InputRefusal)> {
    match result {
        Err(ToolError::InputRefused { completed, refusal }) => Ok((completed, refusal)),
        other => Err(format!("not refused: {other:?}").into()),
    }
}

#[test]
fn a_slider_is_dragged_and_looks_different() -> Checked {
    let mut f = Fixture::new()?;
    f.with_tool(|session| {
        let slider = id(session, "Slider", "Level")?;
        let image = |session: &ToolSession| {
            let capture = session.call("ui_capture", json!({ "id": slider })).wait();
            capture.map(|capture| capture.images)
        };
        let before = image(session)?;
        let drag = json!([{ "do": "drag", "id": slider, "to": [0.9, 0.5] }]);
        let answer = input(session, drag)?;
        assert_eq!(answer["completed_steps"], 1);
        assert_eq!(answer["steps"][0]["handled"], true);
        assert_eq!(answer["steps"][0]["target_changed"], true);
        assert_eq!(answer["steps"][0]["recipient"]["name"], "Level");
        let value = answer["target"]["value"]["number"].as_f64();
        assert!(value.is_some_and(|value| value > 0.8), "{answer}");
        assert_ne!(image(session)?, before);
        Ok(())
    })?;
    assert!(f.level.snapshot().get()?.base > 0.8, "it is committed");
    f.assert_neutral();
    Ok(())
}

#[test]
fn a_field_is_filled_in_like_a_user_does() -> Checked {
    let mut f = Fixture::new()?;
    f.with_tool(|session| {
        let field = id(session, "TextInput", "Title")?;
        let text = json!({ "do": "text", "id": field, "text": "new title" });
        let unfocused = refusal(input(session, json!([text])))?;
        let expected = InputRefusal::NotFocused {
            id: field.as_u64().ok_or("no id")?,
        };
        assert_eq!(unfocused, (0, expected));
        let steps = json!([
            { "do": "click", "id": field },
            { "do": "key", "key": "Primary+A", "id": field },
            text,
            { "do": "key", "key": "Enter", "id": field },
        ]);
        let answer = input(session, steps)?;
        assert_eq!(answer["target"]["value"], "new title");
        assert_eq!(answer["focused"]["id"], field);
        Ok(())
    })?;
    assert_eq!(f.text.get()?, "new title");
    f.assert_neutral();
    Ok(())
}

/// Conceals what it shows and takes no text.
struct Badge;
/// Takes text itself, without an editor.
struct Digits(Signal<f64>);
impl Component for Digits {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        cx.read(&self.0.read_only()).map(drop)
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::from([80, 20]))
    }
    fn focusable(&self) -> bool {
        true
    }
    fn text_input(&mut self, _: &mut EventContext, text: &str) -> Result<(), RuntimeError> {
        text.parse().map_or(Ok(()), |number| self.0.set(number))
    }
    fn inspect(&self) -> ComponentDetails {
        let semantics = Semantics::new(SemanticRole::NumberInput).name("Digits");
        let value = SemanticValue::Number {
            value: self.0.get().unwrap_or_default(),
            minimum: None,
            maximum: None,
        };
        ComponentDetails {
            semantics: Some(semantics.value(value).actions([SemanticAction::SetValue])),
            ..ComponentDetails::default()
        }
    }
}
/// Has the focus though it is disabled.
struct Idle;
impl Component for Idle {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::from([80, 20]))
    }
    fn focusable(&self) -> bool {
        true
    }
    fn inspect(&self) -> ComponentDetails {
        let semantics = Semantics::new(SemanticRole::TextInput).name("Idle");
        ComponentDetails {
            semantics: Some(semantics.disabled(true)),
            ..ComponentDetails::default()
        }
    }
}
impl Component for Badge {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::from([80, 20]))
    }
    fn focusable(&self) -> bool {
        true
    }
    fn inspect(&self) -> ComponentDetails {
        let semantics = Semantics::new(SemanticRole::Readout).name("Badge");
        ComponentDetails {
            semantics: Some(semantics.protected(true)),
            ..ComponentDetails::default()
        }
    }
}

/// These have no editor before the first character, or do not tell of it.
#[test]
fn text_goes_where_a_keyboard_types() -> Checked {
    let mut f = Fixture::new()?;
    let (level, _host) = f.ui.parameter(
        ParameterId::new(2, 1, "gain")?,
        ParameterSpec::new("Gain", 0.0_f32, 1.0, 0.5)?,
    )?;
    let (track, _tracks) = f.ui.parameter(
        ParameterId::new(3, 1, "track")?,
        ParameterSpec::new("Track", 0.0_f32, 1.0, 0.5)?,
    )?;
    let (count, secret) = (f.ui.signal(4_i64), f.ui.signal(String::new()));
    let secret_field = TextField::new(secret.clone()).concealed(true);
    let rows = Column::new([
        Element::new("push", Button::new("Push", |_| Ok(()))),
        Element::new("count", InlineInteger::new(count.clone())).with_label("Count"),
        Element::new("gain", InlineSlider::new(level.clone())),
        Element::new("track", Slider::new(track)),
        Element::new("secret", secret_field).with_label("Password"),
        Element::new("fixed", InlineInteger::new(count.clone()).read_only())
            .with_label("Fixed count"),
        Element::new(
            "fixed-secret",
            TextField::new(secret.clone()).concealed(true).read_only(),
        )
        .with_label("Fixed password"),
        Element::new("badge", Badge),
    ]);
    let page = f.ui.mount_tree(Element::new("fields", rows))?;
    let push = f.ui.find(&page, &["push"])?.ok_or("no button")?;
    f.ui.focus(&push)?;
    f.with_tool(|session| {
        let push = id(session, "Button", "Push")?;
        let typed = |id: &Value, text: &str| json!({ "do": "text", "id": id, "text": text });
        let key = |key: &str| json!({ "do": "key", "key": key });
        let (_, reason) = refusal(input(session, json!([typed(&push, "1")])))?;
        assert_eq!(reason.code(), "not_an_editor");

        let count = id(session, "NumberInput", "Count")?;
        let answer = input(
            session,
            json!([key("Tab"), typed(&count, "37"), key("Enter")]),
        )?;
        assert_eq!(answer["steps"][1].get("handled"), None, "{answer}");
        // A letter does not start a number.
        let answer = input(session, json!([typed(&count, "x")]))?;
        assert_eq!(answer["steps"][0]["handled"], false, "{answer}");

        let gain = id(session, "Slider", "Gain")?;
        let answer = input(
            session,
            json!([
                key("Tab"),
                typed(&gain, "0."),
                typed(&gain, "25"),
                key("Enter")
            ]),
        )?;
        assert_eq!(answer["steps"][1].get("handled"), None, "{answer}");

        // This one has no field to type in.
        let track = id(session, "Slider", "Track")?;
        let answer = input(session, json!([key("Tab"), typed(&track, "1")]))?;
        assert_eq!(answer["steps"][1]["handled"], false, "{answer}");

        let secret = id(session, "TextInput", "Password")?;
        let answer = input(
            session,
            json!([key("Tab"), typed(&secret, "pass"), key("Enter")]),
        )?;
        assert_eq!(answer["steps"][1].get("handled"), None, "{answer}");
        assert!(!answer.to_string().contains("pass"), "{answer}");

        for name in ["Fixed count", "Fixed password", "Badge"] {
            let role = match name {
                "Fixed count" => "NumberInput",
                "Fixed password" => "TextInput",
                _ => "Readout",
            };
            let fixed = id(session, role, name)?;
            let (_, reason) = refusal(input(session, json!([key("Tab"), typed(&fixed, "1")])))?;
            let expected = if role == "Readout" {
                "not_an_editor"
            } else {
                "read_only"
            };
            assert_eq!(reason.code(), expected, "{name}");
        }
        Ok(())
    })?;
    assert_eq!(count.get()?, 37);
    assert_eq!(level.snapshot().get()?.base, 0.25);
    assert_eq!(secret.get()?, "pass");
    f.assert_neutral();
    Ok(())
}

/// The part of a `Select` that shows is its child, and its list is drawn in a
/// surface that takes presses elsewhere.
#[test]
fn a_choice_is_made_in_a_composite_control() -> Checked {
    let mut f = Fixture::new()?;
    f.with_tool(|session| {
        let part = find(session, "ComboBox", None)?;
        let opened = input(session, json!([{ "do": "click", "id": part["parent"] }]))?;
        assert_eq!(opened["steps"][0]["recipient"]["id"], part["id"]);
        let save = id(session, "Button", "Save")?;
        let (_, reason) = refusal(input(session, json!([{ "do": "click", "id": save }])))?;
        assert_eq!(reason.code(), "would_dismiss");

        let list = find(session, "ListBox", None)?;
        // A row that cannot be chosen can still be looked at.
        let never = json!({ "id": list["id"], "item_name": "Never" });
        let hit = session.call("ui_hit_test", never).wait()?.structured;
        assert_eq!(hit["reaches_target"], true);
        let never = json!([{ "do": "click", "id": list["id"], "item_name": "Never" }]);
        assert_eq!(refusal(input(session, never))?.1.code(), "disabled");
        let missing = json!([{ "do": "click", "id": list["id"], "item_name": "Other" }]);
        assert_eq!(refusal(input(session, missing))?.1.code(), "no_such_item");
        let moved = json!([{ "do": "click", "id": list["id"], "item": 0, "item_name": "Fast" }]);
        assert_eq!(refusal(input(session, moved))?.1.code(), "no_such_item");
        input(
            session,
            json!([{ "do": "click", "id": list["id"], "item_name": "Fast" }]),
        )?;
        let part = find(session, "ComboBox", None)?;
        assert_eq!(part["value"]["label"], "Fast");
        Ok(())
    })
}

#[test]
fn what_cannot_be_pressed_is_refused() -> Checked {
    let mut f = Fixture::new()?;
    f.with_tool(|session| {
        let click = |id: &Value| input(session, json!([{ "do": "click", "id": id }]));
        let locked = id(session, "Button", "Locked")?;
        assert_eq!(refusal(click(&locked))?.1.code(), "disabled");
        assert_eq!(refusal(click(&json!(999_999)))?.1.code(), "gone");
        let below = id(session, "Button", "Below")?;
        assert_eq!(refusal(click(&below))?.1.code(), "not_in_view");
        let save = id(session, "Button", "Save")?;
        let outside = json!([{ "do": "click", "id": save, "at": [1.5, 0.5] }]);
        assert_eq!(refusal(input(session, outside))?.1.code(), "not_in_view");
        let far = json!([{ "do": "drag", "id": save, "by": [5000, 0] }]);
        assert_eq!(refusal(input(session, far))?.1.code(), "outside_window");

        // The steps before a refused one are done.
        let steps = json!([
            { "do": "click", "id": save },
            { "do": "click", "id": locked },
            { "do": "click", "id": save },
        ]);
        assert_eq!(refusal(input(session, steps))?.0, 1);

        let steps = json!([{ "do": "reveal", "id": below }, { "do": "click", "id": below }]);
        let answer = input(session, steps)?;
        assert_eq!(answer["completed_steps"], 2);
        assert_eq!(answer["target"]["placement"], "in_view");
        Ok(())
    })?;
    assert_eq!(f.saves.get()?, 1);
    Ok(())
}

/// An application can mount beside its first interface, and replace that.
#[test]
fn what_is_mounted_later_is_revealed_too() -> Checked {
    fn page(key: &str, name: &str) -> Checked<Element> {
        let rows = Column::new([
            Element::new(
                "space",
                Container::new(Element::new("note", Label::new("Note")))
                    .preferred_size(Size::new(100.0, 900.0)?),
            ),
            Element::new("end", Button::new(name.to_owned(), |_| Ok(()))),
        ]);
        let rows = ScrollArea::new(Element::new("rows", rows));
        Ok(Element::new(key, rows))
    }
    let mut ui = Runtime::with_fonts(FontSource::fixed(
        FontData::from_static(pert_ui_noto::SANS),
        FontData::from_static(pert_ui_noto::SANS_MONO),
    )?);
    ui.set_viewport(Viewport::new(400.0, 400.0, 1.0)?)?;
    let options =
        ToolOptions::new("Test", HostKind::Headless).grants(ToolGrants::new().input(true));
    let host = ToolHost::attach(&mut ui, options)?;
    let session = host.client().open_session(ToolGrants::new().input(true))?;
    let answer = |ui: &mut Runtime, tool: &str, arguments: Value| {
        let mut call = session.call(tool, arguments);
        loop {
            // A mistake of the tool's own would fail the flush.
            ui.flush(ui.now())?;
            if let Some(result) = call.try_result() {
                return Checked::Ok(result.map(|output| output.structured));
            }
            std::thread::yield_now();
        }
    };
    let reveal = |id: &Value| json!({ "steps": [{ "do": "reveal", "id": id }] });
    let bring = |ui: &mut Runtime, name: &str| -> Checked<Value> {
        let wanted = json!({ "role": "Button", "name": name });
        let found = answer(ui, "ui_inspect", wanted)??;
        let button = &found["components"][0];
        assert_eq!(button["placement"], "out_of_view", "{found}");
        let after = answer(ui, "ui_input", reveal(&button["id"]))??;
        assert_eq!(after["target"]["placement"], "in_view", "{after}");
        Ok(button["id"].clone())
    };

    // Nothing is mounted yet.
    assert_eq!(answer(&mut ui, "ui_inspect", json!({}))??["matched"], 0);
    let missing = answer(&mut ui, "ui_input", reveal(&json!(1)))?;
    assert_eq!(refusal(missing)?, (0, InputRefusal::Gone));

    let first = ui.mount_tree(page("document", "First")?)?;
    let old = bring(&mut ui, "First")?;
    ui.mount_tree(page("beside", "Beside")?)?;
    bring(&mut ui, "Beside")?;
    ui.replace_root(&first, page("document", "Second")?)?;
    bring(&mut ui, "Second")?;
    let replaced = answer(&mut ui, "ui_input", reveal(&old))?;
    assert_eq!(refusal(replaced)?, (0, InputRefusal::Gone));
    Ok(())
}

/// What is left of a control in view can be pressed, and the rest cannot.
#[test]
fn a_partly_scrolled_control_is_pressed_where_it_shows() -> Checked {
    let mut f = Fixture::new()?;
    f.with_tool(|session| {
        let area = session.call("ui_inspect", json!({ "key": "scroll" }));
        let area = area.wait()?.structured["components"][0]["id"].take();
        let slider = id(session, "Slider", "Level")?;
        let save = json!({ "role": "Button", "name": "Save", "geometry": true });
        let save = session.call("ui_inspect", save).wait()?.structured;
        let save = &save["components"][0];
        let top = save["bounds"][1].as_f64().ok_or("no bounds")?;
        let height = save["bounds"][3].as_f64().ok_or("no bounds")?;
        // Until a quarter of the button is left.
        let by = json!([0, top + height * 0.75]);
        let steps = json!([
            { "do": "scroll", "id": area, "by": by },
            { "do": "click", "id": save["id"] },
        ]);
        let answer = input(session, steps)?;
        assert_eq!(answer["target"]["placement"], "clipped");
        // The wheel passes through what is at that place, here a button.
        let back = json!([{ "do": "scroll", "id": area, "at": [0.05, 0.01], "by": [0, 1] }]);
        assert_eq!(input(session, back)?["steps"][0]["handled"], true);
        let hidden = json!([{ "do": "click", "id": save["id"], "at": [0.5, 0.2] }]);
        assert_eq!(refusal(input(session, hidden))?.1.code(), "not_in_view");
        let gone = json!([{ "do": "drag", "id": slider, "to": [0.9, 0.5] }]);
        assert_eq!(refusal(input(session, gone))?.1.code(), "not_in_view");
        Ok(())
    })?;
    assert_eq!(f.saves.get()?, 1);
    assert_eq!(f.level.snapshot().get()?.base, 0.5);
    Ok(())
}

/// Two calls are two clicks however fast they come, and a double click is one.
#[test]
fn clicks_are_joined_only_when_asked_to() -> Checked {
    let mut f = Fixture::new()?;
    let clicks = f.clicks.clone();
    let seen = f.ui.signal(Vec::new());
    let record = seen.clone();
    let note = f.ui.mailbox(pert_ui::Capacity::new(4)?, move |_, ()| {
        let latest = clicks.get()?;
        record.update(|seen| seen.push(latest))
    })?;
    let note = note.sender();
    f.with_tool(move |session| {
        let target = id(session, "Button", "Clicks")?;
        for count in [1, 1, 2, 1] {
            let click = json!([{ "do": "click", "id": target, "count": count }]);
            input(session, click)?;
            note.send(()).map_err(|_| "refused")?;
        }
        Ok(())
    })?;
    f.ui.flush(f.ui.now())?;
    assert_eq!(seen.get()?, [1, 1, 2, 1]);
    Ok(())
}

#[test]
fn a_dialog_and_a_replacement_are_told_from_the_target() -> Checked {
    let mut f = Fixture::new()?;
    let host = f.attach(Duration::from_secs(20))?;
    let session = open(&host.client())?;
    let numbers = |f: &mut Fixture, name: &str| {
        let arguments = json!({ "role": "Button", "name": name });
        let found = f.answer(session.call("ui_inspect", arguments))??;
        Checked::Ok(found["components"][0]["id"].clone())
    };
    let click = |id: &Value| {
        let steps = json!([{ "do": "click", "id": id }]);
        session.call("ui_input", json!({ "steps": steps }))
    };
    let old = numbers(&mut f, "Item")?;
    for generation in [1, 2] {
        f.generation.set(generation)?;
        f.ui.flush(f.ui.now())?;
    }
    assert_ne!(numbers(&mut f, "Item")?, old);
    assert_eq!(refusal(f.answer(click(&old))?)?, (0, InputRefusal::Gone));

    let save = numbers(&mut f, "Save")?;
    f.dialog.open()?;
    let blocked = refusal(f.answer(click(&save))?)?;
    assert_eq!(blocked.1.code(), "blocked");
    assert_eq!(f.saves.get()?, 0);
    Ok(())
}

/// An application error reaches the tool and the host, and no button stays
/// down.
#[test]
fn an_error_during_input_is_reported_and_lets_go() -> Checked {
    let mut f = Fixture::new()?;
    f.with_tool(|session| {
        let broken = id(session, "Button", "Broken")?;
        let save = id(session, "Button", "Save")?;
        let steps = json!([
            { "do": "click", "id": save },
            { "do": "click", "id": broken, "modifiers": "Shift" },
        ]);
        match input(session, steps) {
            Err(
                error @ ToolError::InputFailed {
                    completed: 1,
                    sent: true,
                    ..
                },
            ) => {
                let json = error.to_mcp_json();
                assert_eq!(json["structuredContent"]["error"]["completed_steps"], 1);
            }
            other => return Err(format!("{other:?}").into()),
        }
        // Input goes on.
        input(session, json!([{ "do": "click", "id": save }]))?;
        Ok(())
    })?;
    assert_eq!(f.saves.get()?, 2);
    f.assert_neutral();
    Ok(())
}

/// Whatever ends a call before the interface takes it, the click never comes.
#[test]
fn a_step_that_was_given_up_never_runs() -> Checked {
    let mut f = Fixture::new()?;
    let host = f.attach(Duration::from_millis(100))?;
    let client = host.client();
    let session = open(&client)?;
    let save = f.answer(session.call("ui_inspect", json!({ "key": "save" })))??;
    let save = save["components"][0]["id"].clone();
    let steps = json!({ "steps": [{ "do": "click", "id": save }] });
    let click = |session: &ToolSession| session.call("ui_input", steps.clone());

    // The interface is busy, and what waits for it adds up to its queue.
    for _ in 0..ToolHost::MAX_CALLS + 2 {
        let expired = click(&session).wait().map(|output| output.structured);
        assert_eq!(refusal(expired)?, (0, InputRefusal::Expired));
    }
    f.ui.flush(f.ui.now())?;
    assert_eq!(f.saves.get()?, 0);

    // The client cancels its call, or leaves, when the step is on its way.
    drop(host);
    let host = f.attach(Duration::from_secs(20))?;
    let client = host.client();
    let session = open(&client)?;
    for leaves in [false, true] {
        let session = open(&client)?;
        let sent = f.on_its_way(|| click(&session))?;
        assert_eq!(click(&session).wait(), Err(ToolError::InputInUse));
        let expected = if leaves {
            session.close();
            ToolError::Closed
        } else {
            sent.cancel();
            ToolError::Cancelled
        };
        assert_eq!(sent.wait(), Err(expected));
        f.ui.flush(f.ui.now())?;
        assert_eq!(f.saves.get()?, 0);
    }

    // The next one works.
    let clicked = loop {
        match f.answer(click(&session))? {
            // The thread of the lost call may still be on its way out.
            Err(ToolError::InputInUse) => std::thread::yield_now(),
            other => break other?,
        }
    };
    assert_eq!(clicked["steps"][0]["handled"], true);
    assert_eq!(f.saves.get()?, 1);
    f.assert_neutral();
    Ok(())
}

/// A step that was running when the time was up may have had its effect.
#[test]
fn a_step_that_takes_too_long_has_an_unknown_outcome() -> Checked {
    let mut f = Fixture::new()?;
    let host = f.attach(Duration::from_millis(100))?;
    let session = open(&host.client())?;
    let slow = f.answer(session.call("ui_inspect", json!({ "key": "slow" })))??;
    let steps = json!([{ "do": "click", "id": slow["components"][0]["id"] }]);
    let answer = f.answer(session.call("ui_input", json!({ "steps": steps })))?;
    assert_eq!(
        answer,
        Err(ToolError::OutcomeUnknown { completed: Some(0) })
    );
    f.assert_neutral();
    Ok(())
}

#[test]
fn input_needs_its_grant_and_a_free_keyboard() -> Checked {
    let mut f = Fixture::new()?;
    let host = f.attach(Duration::from_secs(20))?;
    let reader = host.client().open_session(ToolGrants::new())?;
    assert!(reader.tools().iter().all(|tool| tool.read_only));
    let refused = reader.call("ui_input", json!({ "steps": [] })).wait();
    assert_eq!(refused, Err(ToolError::UnknownTool));

    let session = open(&host.client())?;
    let shift = Modifiers {
        shift: true,
        ..Modifiers::default()
    };
    f.ui.native_modifiers(shift)?;
    let steps = json!({ "steps": [{ "do": "key", "key": "A" }] });
    let held = refusal(f.answer(session.call("ui_input", steps.clone()))?)?;
    assert_eq!(held, (0, InputRefusal::InputHeld));
    f.ui.native_modifiers(Modifiers::default())?;
    let answer = f.answer(session.call("ui_input", steps))??;
    assert_eq!(answer["steps"][0]["handled"], false);
    Ok(())
}

/// A shortcut reaches its command without a target.
#[test]
fn a_shortcut_runs_its_command() -> Checked {
    let mut f = Fixture::new()?;
    let saves = f.saves.clone();
    f.ui.register_command(
        "Save",
        CommandScope::Application,
        vec![KeyChord::primary('s')],
        move |_, _| saves.update(|saves| *saves += 10),
    )?;
    f.with_tool(|session| {
        let answer = input(
            session,
            json!([{ "do": "key", "key": "Primary+S", "count": 2 }]),
        )?;
        assert_eq!(answer["steps"][0]["handled"], true);
        assert!(answer.get("target").is_none());
        Ok(())
    })?;
    assert_eq!(f.saves.get()?, 20);
    f.assert_neutral();
    Ok(())
}

/// A number is set without a gesture, exactly, and refused with the reason.
#[test]
fn a_control_is_set_to_a_number() -> Checked {
    let mut f = Fixture::new()?;
    let spec = ParameterSpec::new("Gain", 0.0_f32, 2.0, 0.5)?;
    let (gain, _host) = f.ui.parameter(ParameterId::new(2, 1, "gain")?, spec)?;
    let note = f.ui.signal(String::new());
    let count = f.ui.signal(4_i64);
    let rows = Column::new([
        Element::new("gain", Slider::new(gain.clone())),
        Element::new("note", TextField::new(note)).with_label("Note"),
        Element::new("fixed", InlineInteger::new(count.clone()).read_only()).with_label("Fixed"),
        Element::new("count", InlineInteger::new(count.clone())).with_label("Count"),
    ]);
    f.ui.mount_tree(Element::new("fields", rows))?;
    f.with_tool(|session| {
        let set = |id: &Value, value: Value| json!({ "do": "set_value", "id": id, "value": value });
        let gain = id(session, "Slider", "Gain")?;
        let count = id(session, "NumberInput", "Count")?;
        let answer = input(
            session,
            json!([set(&count, json!(7)), set(&gain, json!(1.25))]),
        )?;
        assert_eq!(answer["target"]["value"]["number"], 1.25, "{answer}");
        assert_eq!(answer["steps"][1]["target_changed"], true);
        assert_eq!(answer["focused"], Value::Null);

        let why = |step: Value| Checked::Ok(refusal(input(session, json!([step])))?.1.code());
        assert_eq!(why(set(&gain, json!(2.5)))?, "number_refused");
        assert_eq!(why(set(&count, json!(7.5)))?, "number_refused");
        let note = id(session, "TextInput", "Note")?;
        assert_eq!(why(set(&note, json!(1)))?, "no_number");
        // Would be stored as another whole number.
        let long = input(session, json!([set(&count, json!((1_i64 << 53) + 1))]));
        assert!(matches!(long, Err(ToolError::InvalidArguments(_))));
        let held = [json!({ "do": "press", "id": gain }), set(&count, json!(8))];
        let held = refusal(input(session, held.into()))?;
        assert_eq!((held.0, held.1.code()), (1, "input_held"));
        assert_eq!(why(set(&json!(9999), json!(8)))?, "input_held");
        input(session, json!([{ "do": "cancel" }]))?;
        let fixed = id(session, "NumberInput", "Fixed")?;
        assert_eq!(why(set(&fixed, json!(1)))?, "read_only");
        // A click on the number starts to edit it as text.
        input(session, json!([{ "do": "click", "id": count }]))?;
        assert_eq!(why(set(&count, json!(8)))?, "being_edited");
        let wrong = input(session, json!([set(&gain, json!("1"))]));
        assert!(matches!(wrong, Err(ToolError::InvalidArguments(_))));
        Ok(())
    })?;
    assert_eq!(gain.snapshot().get()?.base, 1.25);
    assert_eq!(count.get()?, 7);
    Ok(())
}

/// What keeps a number from being set is told as it is for the pointer.
#[test]
fn a_number_is_not_set_behind_a_dialog_or_out_of_sight() -> Checked {
    let mut f = Fixture::new()?;
    let page = Tab::new("page", "Page", Element::new("label", Label::new("Shown")));
    let hidden = Element::new("depth", Slider::new(f.level.clone()));
    let tabs = Tabs::new([page, Tab::new("other", "Other", hidden)]);
    f.ui.mount_tree(Element::new("tabs", tabs))?;
    f.dialog.open()?;
    f.with_tool(|session| {
        for (key, code) in [("level", "blocked"), ("depth", "not_in_view")] {
            let found = session.call("ui_inspect", json!({ "key": key, "hidden": true }));
            let id = &found.wait()?.structured["components"][0]["id"];
            let step = json!([{ "do": "set_value", "id": id, "value": 0.25 }]);
            assert_eq!(refusal(input(session, step))?.1.code(), code, "{key}");
        }
        Ok(())
    })?;
    assert_eq!(f.level.snapshot().get()?.base, 0.5);
    Ok(())
}

/// An application that flushes with the same time over and over gets the reason,
/// not a step that runs out of time.
#[test]
fn a_clock_that_stands_still_is_the_reason() -> Checked {
    let mut f = Fixture::new()?;
    let host = f.attach(Duration::from_secs(20))?;
    let session = open(&host.client())?;
    let save = f.answer(session.call("ui_inspect", json!({ "key": "save" })))??;
    let save = save["components"][0]["id"].clone();
    let click = || {
        session.call(
            "ui_input",
            json!({ "steps": [{ "do": "click", "id": save }] }),
        )
    };
    f.answer(click())??;
    let started = std::time::Instant::now();
    let (completed, refusal) = refusal(f.answer(click())?)?;
    assert!(
        matches!(refusal, InputRefusal::TooSoon { paused: false, .. }),
        "{refusal:?}"
    );
    assert_eq!(completed, 0);
    assert!(started.elapsed() < Duration::from_secs(10));
    assert_eq!(f.saves.get()?, 1);
    Ok(())
}

/// Text without an id goes where a keyboard types, and nowhere without a focus.
#[test]
fn text_goes_to_what_has_the_focus() -> Checked {
    let mut f = Fixture::new()?;
    f.with_tool(|session| {
        let typed = json!({ "do": "text", "text": "!" });
        let nowhere = refusal(input(session, json!([typed])))?;
        assert_eq!(nowhere.1, InputRefusal::NothingFocused);
        let title = id(session, "TextInput", "Title")?;
        let end = json!({ "do": "key", "key": "End" });
        let answer = input(session, json!([{ "do": "click", "id": title }, end, typed]))?;
        assert_eq!(answer["focused"]["id"], title);
        let twice = json!([{ "do": "text", "text": "!", "id": title, "window": 1 }]);
        let twice = input(session, twice);
        assert!(matches!(twice, Err(ToolError::InvalidArguments(_))));
        Ok(())
    })?;
    assert_eq!(f.text.get()?, "old!");
    Ok(())
}

/// It makes no difference whether the step names what has the focus.
#[test]
fn text_is_refused_by_a_disabled_component_with_the_focus() -> Checked {
    let mut f = Fixture::new()?;
    let idle = f.ui.mount_tree(Element::new("idle", Idle))?;
    f.ui.flush(f.ui.now())?;
    f.ui.focus(&idle)?;
    f.with_tool(|session| {
        let idle = id(session, "TextInput", "Idle")?;
        for step in [
            json!({ "do": "text", "text": "!" }),
            json!({ "do": "text", "text": "!", "id": idle }),
        ] {
            assert_eq!(refusal(input(session, json!([step])))?.1.code(), "disabled");
        }
        Ok(())
    })
}

/// Only what nothing reacted to is told as not handled.
#[test]
fn text_that_a_component_takes_without_an_editor_is_not_ignored() -> Checked {
    let mut f = Fixture::new()?;
    let number = f.ui.signal(0.0);
    let digits = Element::new("digits", Digits(number.clone()));
    let digits = f.ui.mount_tree(digits)?;
    f.ui.flush(f.ui.now())?;
    f.ui.focus(&digits)?;
    f.with_tool(|session| {
        for (text, handled) in [("7", None), ("x", Some(false))] {
            let answer = input(session, json!([{ "do": "text", "text": text }]))?;
            let told = answer["steps"][0].get("handled").and_then(Value::as_bool);
            assert_eq!(told, handled, "{answer}");
        }
        Ok(())
    })?;
    assert_eq!(number.get()?, 7.0);
    Ok(())
}
