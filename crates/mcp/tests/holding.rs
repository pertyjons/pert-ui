//! Keys and buttons that a session holds between its calls: what can be seen
//! meanwhile, and that nothing is completed when they are let go of.
use pert_ui::{
    ApplicationError, Viewport, component::*, host::HostIntegration, parameter::*, prelude::*,
};
use pert_ui_mcp::{
    HostKind, InputRefusal, ToolError, ToolGrants, ToolHost, ToolOptions, ToolSession,
};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

type Checked<T = ()> = Result<T, Box<dyn std::error::Error>>;

const LONG: Duration = Duration::from_secs(3600);

/// The interface under test, which the tests flush by hand.
struct Fixture {
    ui: Runtime,
    level: Parameter<f32>,
    saves: Signal<u32>,
    fails: Signal<bool>,
    tools: ToolHost,
    root: WidgetId,
    started: Instant,
    _host: ParameterHost<f32>,
}

impl Fixture {
    fn new(hold: Duration) -> Checked<Self> {
        let mut ui = Runtime::with_fonts(FontSource::fixed(
            FontData::from_static(pert_ui_noto::SANS),
            FontData::from_static(pert_ui_noto::SANS_MONO),
        )?);
        ui.set_viewport(Viewport::new(400.0, 300.0, 1.0)?)?;
        let (level, host) = ui.parameter(
            ParameterId::new(1, 1, "level")?,
            ParameterSpec::new("Level", 0.0_f32, 1.0, 0.5)?,
        )?;
        let (saves, fails) = (ui.signal(0), ui.signal(false));
        let count = saves.clone();
        let save = Button::new("Save", move |_| count.update(|saves| *saves += 1));
        let failing = fails.clone();
        let broken = Dynamic::new(fails.read_only(), move |_, fails| {
            let failing = failing.clone();
            let name = if *fails { "Broken" } else { "Whole" };
            let press = move |_: &mut EventContext| match failing.get()? {
                true => Err(ApplicationError::from("the disk is full").into()),
                false => failing.set(true),
            };
            Element::new("broken", Button::new(name, press))
        });
        let tabs = Tabs::new([
            Tab::new(
                "tool",
                "Tool",
                Element::new("level", Slider::new(level.clone())),
            ),
            Tab::new("other", "Other", Element::new("label", Label::new("Other"))),
        ]);
        let page = Column::new([
            Element::new("save", save),
            Element::new("dynamic", broken),
            Element::new("tabs", tabs),
        ]);
        let root = ui.mount_tree(Element::new("page", page))?;
        ui.flush(ui.now())?;
        let options = ToolOptions::new("Test", HostKind::Headless)
            .grants(ToolGrants::new().input(true))
            .call_timeout(Duration::from_secs(5))
            .hold_timeout(hold);
        let tools = ToolHost::attach(&mut ui, options)?;
        Ok(Self {
            ui,
            level,
            saves,
            fails,
            tools,
            root,
            started: Instant::now(),
            _host: host,
        })
    }

    /// Flushes on a clock that goes on, as a host's does.
    fn flush(&mut self) -> Result<(), RuntimeError> {
        self.ui.flush(self.started.elapsed()).map(drop)
    }

    fn session(&self) -> Checked<ToolSession> {
        let client = self.tools.client();
        Ok(client.open_session(client.grants())?)
    }

    fn ask(
        &mut self,
        session: &ToolSession,
        tool: &str,
        arguments: Value,
    ) -> Checked<Result<Value, ToolError>> {
        let mut call = session.call(tool, arguments);
        loop {
            // A step's error is the host's as well, and its call has it too.
            let _ = self.flush();
            if let Some(result) = call.try_result() {
                return Ok(result.map(|output| output.structured));
            }
            std::thread::sleep(Duration::from_micros(200));
        }
    }

    fn input(&mut self, session: &ToolSession, steps: Value) -> Checked<Result<Value, ToolError>> {
        self.ask(session, "ui_input", json!({ "steps": steps }))
    }

    fn refused(&mut self, session: &ToolSession, step: Value) -> Checked<&'static str> {
        match self.input(session, json!([step]))? {
            Err(ToolError::InputRefused { refusal, .. }) => Ok(refusal.code()),
            other => Err(format!("not refused: {other:?}").into()),
        }
    }

    fn id(&mut self, session: &ToolSession, role: &str, name: &str) -> Checked<Value> {
        let filter = json!({ "role": role, "name": name });
        let mut found = self.ask(session, "ui_inspect", filter)??;
        assert_eq!(found["matched"], 1, "{role} {name}");
        Ok(found["components"][0]["id"].take())
    }

    /// Presses the slider and moves it, so that it shows about 0.9.
    fn grab(&mut self, session: &ToolSession) -> Checked<Value> {
        let slider = self.id(session, "Slider", "Level")?;
        let steps = json!([
            { "do": "press", "id": slider },
            { "do": "move", "id": slider, "at": [0.9, 0.5] },
        ]);
        let moved = self.input(session, steps)??;
        assert_eq!(moved["holding"]["button"], "primary");
        assert_eq!(moved["target"]["id"], slider);
        let shown = moved["target"]["value"]["number"].as_f64();
        assert!(shown.is_some_and(|shown| shown > 0.8), "{moved}");
        Ok(slider)
    }

    fn level(&self) -> Checked<f32> {
        Ok(self.level.snapshot().get()?.base)
    }

    fn is_neutral(&self) -> bool {
        let state = self.ui.interaction_state();
        let keyboard = self.ui.keyboard();
        !(state.pointer_captured || state.pointer_buttons_claimed || state.dragging)
            && keyboard.pressed().count() == 0
            && keyboard.modifiers() == Modifiers::default()
    }

    /// Flushes as a host does until nothing is held.
    fn flush_until_neutral(&mut self) -> Checked {
        let started = Instant::now();
        while !self.is_neutral() {
            assert!(started.elapsed() < Duration::from_secs(10), "still held");
            self.flush()?;
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok(())
    }

    /// An ordinary click works, so nothing is left behind.
    fn assert_usable(&mut self, session: &ToolSession) -> Checked {
        let before = self.saves.get()?;
        let save = self.id(session, "Button", "Save")?;
        let clicked = self.input(session, json!([{ "do": "click", "id": save }]))??;
        assert!(clicked.get("holding").is_none());
        assert_eq!(self.saves.get()?, before + 1);
        assert!(self.is_neutral());
        Ok(())
    }
}

#[test]
fn a_gesture_goes_on_over_several_calls() -> Checked {
    let mut f = Fixture::new(LONG)?;
    let session = f.session()?;
    let slider = f.grab(&session)?;
    // Other tools see the interface in the middle of it.
    let hit = f.ask(&session, "ui_hit_test", json!({ "id": slider }))??;
    assert_eq!(hit["reaches"], "captured");
    let back = f.input(&session, json!([{ "do": "move", "by": [-60, 0] }]))??;
    assert_eq!(back["steps"][0]["target_changed"], true);
    // Told with the digits that 32 bits hold.
    let number = |answer: &Value| {
        let number = answer["target"]["value"]["number"].as_f64();
        number.map(|number| number as f32)
    };
    let shown = number(&back);
    let released = f.input(&session, json!([{ "do": "release" }]))??;
    assert!(released.get("holding").is_none());
    assert_eq!(number(&released), shown);
    assert_eq!(Some(f.level()?), shown);
    assert_ne!(f.level()?, 0.5);
    assert!(f.is_neutral());
    f.assert_usable(&session)
}

#[test]
fn a_cancelled_gesture_changes_nothing() -> Checked {
    let mut f = Fixture::new(LONG)?;
    let session = f.session()?;
    f.grab(&session)?;
    let cancelled = f.input(&session, json!([{ "do": "cancel" }]))??;
    assert_eq!(cancelled["target"]["value"]["number"], 0.5);
    assert_eq!(cancelled["steps"][0]["target_changed"], true);
    assert!(f.is_neutral());
    assert_eq!(f.level()?, 0.5);
    // Nothing is held, and that is what was asked for.
    f.input(&session, json!([{ "do": "cancel" }]))??;
    f.assert_usable(&session)
}

#[test]
fn a_forgotten_gesture_is_let_go_of() -> Checked {
    let mut f = Fixture::new(Duration::from_millis(300))?;
    let session = f.session()?;
    f.grab(&session)?;
    assert!(!f.is_neutral());
    f.flush_until_neutral()?;
    assert_eq!(f.level()?, 0.5);
    assert_eq!(
        f.refused(&session, json!({ "do": "release" }))?,
        "nothing_held"
    );
    f.assert_usable(&session)
}

#[test]
fn a_client_that_leaves_lets_go() -> Checked {
    let mut f = Fixture::new(LONG)?;
    let (session, other) = (f.session()?, f.session()?);
    f.grab(&session)?;
    // One that held nothing leaves the gesture alone.
    other.close();
    std::thread::sleep(Duration::from_millis(20));
    f.flush()?;
    assert!(!f.is_neutral());
    drop(session);
    f.flush_until_neutral()?;
    assert_eq!(f.level()?, 0.5);
    let next = f.session()?;
    f.assert_usable(&next)
}

#[test]
fn one_session_holds_at_a_time() -> Checked {
    let mut f = Fixture::new(LONG)?;
    let (session, other) = (f.session()?, f.session()?);
    let slider = f.grab(&session)?;
    let save = f.id(&session, "Button", "Save")?;
    let click = json!({ "do": "click", "id": save });
    for step in [
        &click,
        &json!({ "do": "release" }),
        &json!({ "do": "cancel" }),
    ] {
        assert_eq!(f.refused(&other, step.clone())?, "input_held");
    }
    // The holder cannot press elsewhere either, and keeps what it has.
    for step in [&click, &json!({ "do": "press", "id": slider })] {
        assert_eq!(f.refused(&session, step.clone())?, "input_held");
    }
    let up = json!({ "do": "key_up", "key": "Shift" });
    assert_eq!(f.refused(&session, up)?, "nothing_held");
    let far = json!({ "do": "move", "by": [5000, 0] });
    assert_eq!(f.refused(&session, far)?, "outside_window");
    f.input(&session, json!([{ "do": "release" }]))??;
    assert!(f.level()? > 0.8);
    f.assert_usable(&other)
}

#[test]
fn a_key_acts_when_it_is_released_and_not_when_it_is_cancelled() -> Checked {
    let mut f = Fixture::new(LONG)?;
    let session = f.session()?;
    f.assert_usable(&session)?;
    let save = f.id(&session, "Button", "Save")?;
    let down = json!([{ "do": "key_down", "key": "Space", "id": save }]);
    let held = f.input(&session, down.clone())??;
    assert_eq!(held["holding"]["keys"], json!(["Space"]));
    f.input(&session, json!([{ "do": "cancel" }]))??;
    assert_eq!(f.saves.get()?, 1);
    f.input(&session, down)??;
    let again = json!({ "do": "key", "key": "Space" });
    assert_eq!(f.refused(&session, again)?, "input_held");
    let up = f.input(&session, json!([{ "do": "key_up", "key": "Space" }]))??;
    assert_eq!(up["target"]["id"], save);
    assert_eq!(f.saves.get()?, 2);
    assert!(f.is_neutral());

    // Held modifiers count for the steps that follow, and stay after them.
    let steps = json!([
        { "do": "key_down", "key": "Ctrl+Shift" },
        { "do": "click", "id": save, "modifiers": "Shift" },
    ]);
    let held = f.input(&session, steps)??;
    let keys = json!(["ControlLeft", "ShiftLeft"]);
    assert_eq!(held["holding"]["keys"], keys);
    let both = Modifiers {
        control: true,
        shift: true,
        ..Modifiers::default()
    };
    assert_eq!(f.ui.keyboard().modifiers(), both);
    let up = f.input(&session, json!([{ "do": "key_up", "key": "Shift" }]))??;
    assert_eq!(up["holding"]["keys"], json!(["ControlLeft"]));
    f.input(&session, json!([{ "do": "key_up", "key": "Ctrl" }]))??;
    assert!(f.is_neutral());
    Ok(())
}

/// A person who presses Shift meanwhile ends the gesture and keeps Shift.
#[test]
fn a_person_who_joins_in_takes_over() -> Checked {
    let mut f = Fixture::new(LONG)?;
    let session = f.session()?;
    f.grab(&session)?;
    let shift = Modifiers {
        shift: true,
        ..Modifiers::default()
    };
    f.ui.native_modifiers(shift)?;
    let release = json!({ "do": "release" });
    assert_eq!(f.refused(&session, release)?, "interrupted");
    assert_eq!(f.level()?, 0.5);
    assert_eq!(f.ui.keyboard().modifiers(), shift);
    let save = f.id(&session, "Button", "Save")?;
    let click = json!({ "do": "click", "id": save });
    assert_eq!(f.refused(&session, click)?, "input_held");
    f.ui.native_modifiers(Modifiers::default())?;
    f.assert_usable(&session)
}

/// After the window has lost the focus, what is held later is a person's.
#[test]
fn a_gesture_ends_with_the_focus_and_leaves_the_next_one_alone() -> Checked {
    let mut f = Fixture::new(Duration::from_millis(300))?;
    let session = f.session()?;
    f.grab(&session)?;
    f.ui.clear_focus();
    f.flush()?;
    assert_eq!(f.level()?, 0.5);
    let save = f.id(&session, "Button", "Save")?;
    let place = f.ask(&session, "ui_hit_test", json!({ "id": save }))??;
    let side = |index: usize| place["point"][index].as_f64().unwrap_or_default() as f32;
    let at = Point::new(side(0), side(1))?;
    let person = |kind| PointerEvent::new(at, kind);
    let button = PointerButton::Primary;
    f.ui.pointer_input(person(PointerKind::Press(button)))?;
    // Longer than the hold lasts.
    let started = Instant::now();
    while started.elapsed() < Duration::from_millis(500) {
        f.flush()?;
        std::thread::sleep(Duration::from_millis(5));
    }
    f.ui.pointer_input(person(PointerKind::Release(button)))?;
    f.flush()?;
    assert_eq!(f.saves.get()?, 1, "the person's click counts");

    f.grab(&session)?;
    f.ui.clear_focus();
    let release = json!({ "do": "release" });
    assert_eq!(f.refused(&session, release)?, "interrupted");
    assert_eq!(f.level()?, 0.5);
    f.assert_usable(&session)
}

#[test]
fn an_error_lets_go_of_everything() -> Checked {
    let mut f = Fixture::new(LONG)?;
    let session = f.session()?;
    f.fails.set(true)?;
    let broken = f.id(&session, "Button", "Broken")?;
    let steps = json!([
        { "do": "key_down", "key": "Shift" },
        { "do": "press", "id": broken },
        { "do": "release" },
    ]);
    let failed = f.input(&session, steps)?;
    assert!(
        matches!(
            &failed,
            Err(ToolError::InputFailed {
                completed: 2,
                sent: true,
                ..
            })
        ),
        "{failed:?}"
    );
    assert!(f.is_neutral());
    assert_eq!(
        f.refused(&session, json!({ "do": "key_up", "key": "Shift" }))?,
        "nothing_held"
    );
    f.assert_usable(&session)
}

/// What is held belongs to one window, also while the application works with
/// another, and ends when that window is hidden or goes away.
#[test]
fn a_gesture_belongs_to_its_window() -> Checked {
    let mut f = Fixture::new(LONG)?;
    let session = f.session()?;
    let tabs = f.ui.children(&f.root)?[2].clone();
    let view = f.ui.children(&tabs)?[0].clone();
    let prepared =
        f.ui.prepare_detach(&view, NativeWindowOptions::new("Tool")?)?;
    let detached = f.ui.commit_detach(prepared)?;
    let main = f.ui.primary_window();
    f.ui.select_window(&main)?;
    f.ui.flush_windows(f.ui.now())?;

    let save = f.id(&session, "Button", "Save")?;
    for end in ["release", "hide", "redock"] {
        let slider = f.id(&session, "Slider", "Level")?;
        let level = f.level()?;
        let held = f.input(&session, json!([{ "do": "press", "id": slider }]))??;
        assert_eq!(held["holding"]["window"], detached.id());
        let at = [if level > 0.7 { 0.2 } else { 0.9 }, 0.5];
        f.input(&session, json!([{ "do": "move", "id": slider, "at": at }]))??;
        assert_eq!(f.ui.current_window(), main);
        let click = json!({ "do": "click", "id": save });
        assert_eq!(f.refused(&session, click)?, "input_held");
        let outside = json!({ "do": "move", "id": save });
        assert_eq!(f.refused(&session, outside)?, "outside_window");
        match end {
            "release" => {
                f.input(&session, json!([{ "do": "release" }]))??;
                assert_ne!(f.level()?, level);
                continue;
            }
            "hide" => {
                f.ui.select_window(&detached)?;
                f.ui.set_window_visible(false)?;
                f.ui.set_window_visible(true)?;
                f.ui.select_window(&main)?;
            }
            _ => f.ui.redock(&detached)?,
        }
        let release = json!({ "do": "release" });
        assert_eq!(f.refused(&session, release)?, "interrupted", "{end}");
        assert_eq!(f.level()?, level, "{end}");
    }
    assert_eq!(f.ui.current_window(), main);
    f.assert_usable(&session)
}

#[test]
fn refusals_have_stable_codes() {
    assert_eq!(InputRefusal::NothingHeld.code(), "nothing_held");
    assert_eq!(InputRefusal::Interrupted.code(), "interrupted");
}
