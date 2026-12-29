//! Input that meets an interface which changes, fails or is taken over in the
//! middle of it: what it reaches, and that nothing stays held.
use pert_ui::{Viewport, component::*, host::HostIntegration, prelude::*};
use pert_ui_mcp::{
    HostKind, InputRefusal, ToolError, ToolGrants, ToolHost, ToolOptions, ToolSession,
};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

type Checked<T = ()> = Result<T, Box<dyn std::error::Error>>;
type Act = Box<dyn FnMut(&mut EventContext, Event) -> Result<(), RuntimeError>>;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Event {
    Press,
    Move,
    Release,
    Key(KeyCode, bool, Modifiers),
}

/// A control that takes the pointer while it is pressed, notes everything and
/// does what the test wants at each event.
struct Pad {
    name: &'static str,
    log: Rc<RefCell<Vec<(&'static str, Event)>>>,
    act: Rc<RefCell<Act>>,
    down: bool,
}

impl Pad {
    fn note(&self, cx: &mut EventContext, event: Event) -> Result<InputOutcome, RuntimeError> {
        self.log.borrow_mut().push((self.name, event));
        (self.act.borrow_mut())(cx, event).map(|()| InputOutcome::Handled)
    }
}

impl Component for Pad {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::from([80, 20]))
    }
    fn focusable(&self) -> bool {
        true
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        match event.kind() {
            PointerKind::Press(_) => {
                cx.request_focus();
                cx.capture_pointer()?;
                self.down = true;
                self.note(cx, Event::Press)
            }
            PointerKind::Move if self.down => self.note(cx, Event::Move),
            PointerKind::Release(_) if self.down => {
                cx.release_pointer();
                self.down = false;
                self.note(cx, Event::Release)
            }
            _ => Ok(InputOutcome::Ignored),
        }
    }
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        event: KeyEvent,
        _: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        let down = event.transition == KeyTransition::Pressed;
        let modifiers = cx.modifiers();
        self.note(cx, Event::Key(event.code, down, modifiers))
    }
    fn inspect(&self) -> ComponentDetails {
        let semantics = Semantics::new(SemanticRole::Button).name(self.name);
        ComponentDetails {
            semantics: Some(semantics.action(SemanticAction::Activate)),
            ..ComponentDetails::default()
        }
    }
}

/// A component whose update fails while its signal is set.
struct Fragile(ReadSignal<bool>);
impl Component for Fragile {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        match cx.read(&self.0)? {
            true => Err(ApplicationError::from("the disk is full").into()),
            false => Ok(()),
        }
    }
}

struct Fixture {
    ui: Runtime,
    root: WidgetId,
    tools: ToolHost,
    log: Rc<RefCell<Vec<(&'static str, Event)>>>,
    act: Rc<RefCell<Act>>,
    generation: Signal<u32>,
    shown: Signal<bool>,
    notes: Signal<String>,
    dialog: DialogController,
    broken: Signal<bool>,
    started: Instant,
    /// The time, if it stands still.
    stopped: Option<Duration>,
}

impl Fixture {
    fn new(timeout: Duration, hold: Duration) -> Checked<Self> {
        let mut ui = Runtime::with_fonts(FontSource::fixed(
            FontData::from_static(pert_ui_noto::SANS),
            FontData::from_static(pert_ui_noto::SANS_MONO),
        )?);
        ui.set_viewport(Viewport::new(400.0, 300.0, 1.0)?)?;
        let log = Rc::new(RefCell::new(Vec::new()));
        let act: Rc<RefCell<Act>> = Rc::new(RefCell::new(Box::new(|_, _| Ok(()))));
        let pad = {
            let (log, act) = (log.clone(), act.clone());
            move |name| Pad {
                name,
                log: log.clone(),
                act: act.clone(),
                down: false,
            }
        };
        let (generation, shown) = (ui.signal(0), ui.signal(true));
        let notes = ui.signal("x".repeat(1100));
        let dialog = DialogController::new(&ui);
        let broken = ui.signal(false);
        let ask = Dialog::new(
            dialog.clone(),
            Element::new("anchor", Label::new("Anchor")),
            Element::new("question", Label::new("Continue?")),
        );
        let replaced = pad.clone();
        let (a, b) = (pad("A"), pad("B"));
        let page = Column::new([
            Element::new("a", a),
            Element::new("b", b),
            Element::new(
                "replaced",
                Dynamic::new(generation.read_only(), move |_, generation| {
                    let name = if generation % 2 == 0 { "Old" } else { "New" };
                    Element::new(name, replaced(name))
                }),
            ),
            Element::new(
                "shown",
                Dynamic::new(shown.read_only(), move |_, shown| {
                    let name = if *shown { "C" } else { "D" };
                    Element::new(name, pad(name))
                }),
            ),
            Element::new("notes", TextField::new(notes.clone())).with_label("Notes"),
            Element::new(
                "view",
                Column::new([Element::new("dialog", ask.application_modal())]),
            ),
            Element::new("fragile", Fragile(broken.read_only())),
        ]);
        let root = ui.mount_tree(Element::new("page", page))?;
        ui.flush(ui.now())?;
        let options = ToolOptions::new("Test", HostKind::Headless)
            .grants(ToolGrants::new().input(true))
            .call_timeout(timeout)
            .hold_timeout(hold);
        let tools = ToolHost::attach(&mut ui, options)?;
        Ok(Self {
            ui,
            root,
            tools,
            log,
            act,
            generation,
            shown,
            notes,
            dialog,
            broken,
            started: Instant::now(),
            stopped: None,
        })
    }

    fn patient() -> Checked<Self> {
        Self::new(Duration::from_secs(5), Duration::from_secs(3600))
    }

    fn act(&self, act: impl FnMut(&mut EventContext, Event) -> Result<(), RuntimeError> + 'static) {
        *self.act.borrow_mut() = Box::new(act);
    }

    fn fail_at(&self, wanted: Event) {
        self.act(move |_, event| match event == wanted {
            true => Err(ApplicationError::from("the disk is full").into()),
            false => Ok(()),
        });
    }

    fn session(&self) -> Checked<ToolSession> {
        let client = self.tools.client();
        Ok(client.open_session(client.grants())?)
    }

    fn flush(&mut self) -> Result<(), RuntimeError> {
        let now = self.stopped.unwrap_or_else(|| self.started.elapsed());
        self.ui.flush_windows(now).map(drop)
    }

    fn ask(
        &mut self,
        session: &ToolSession,
        tool: &str,
        arguments: Value,
    ) -> Checked<Result<Value, ToolError>> {
        let mut call = session.call(tool, arguments);
        loop {
            // The error of a step is that of its call too.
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

    fn id(&mut self, session: &ToolSession, name: &str) -> Checked<Value> {
        let mut found = self.ask(session, "ui_inspect", json!({ "name": name }))??;
        assert_eq!(found["matched"], 1, "{name}");
        Ok(found["components"][0]["id"].take())
    }

    fn events(&self) -> Vec<(&'static str, Event)> {
        std::mem::take(&mut self.log.borrow_mut())
    }

    fn is_neutral(&self) -> bool {
        let state = self.ui.interaction_state();
        let keyboard = self.ui.keyboard();
        !(state.pointer_captured || state.pointer_buttons_claimed || state.dragging)
            && keyboard.pressed().count() == 0
            && keyboard.modifiers() == Modifiers::default()
    }

    /// Nothing is held, and an ordinary click arrives.
    fn assert_usable(&mut self, session: &ToolSession) -> Checked {
        assert!(self.is_neutral());
        self.act(|_, _| Ok(()));
        self.events();
        let b = self.id(session, "B")?;
        let started = Instant::now();
        while let Err(error) = self.input(session, json!([{ "do": "click", "id": b }]))? {
            // The thread of a cancelled call may still be on its way out.
            assert_eq!(error, ToolError::InputInUse);
            assert!(started.elapsed() < Duration::from_secs(5));
        }
        assert_eq!(self.events(), [("B", Event::Press), ("B", Event::Release)]);
        assert!(self.is_neutral());
        Ok(())
    }
}

fn stopped(result: Result<Value, ToolError>) -> Checked<(usize, &'static str)> {
    match result {
        Err(ToolError::InputStopped { completed, refusal }) => Ok((completed, refusal.code())),
        other => Err(format!("not stopped: {other:?}").into()),
    }
}

fn refused(result: Result<Value, ToolError>) -> Checked<&'static str> {
    match result {
        Err(ToolError::InputRefused { refusal, .. }) => Ok(refusal.code()),
        other => Err(format!("not refused: {other:?}").into()),
    }
}

const SHIFT: Modifiers = Modifiers {
    control: false,
    alt: false,
    shift: true,
    super_key: false,
};

/// Whatever part of it fails, with nothing else held that would tell.
#[test]
fn a_failing_gesture_leaves_no_button_down() -> Checked {
    let mut f = Fixture::patient()?;
    let session = f.session()?;
    let a = f.id(&session, "A")?;
    let click = json!([{ "do": "click", "id": a }]);
    let press = json!([{ "do": "press", "id": a }]);
    let drag = json!([{ "do": "drag", "id": a, "by": [20, 0] }]);
    for (event, steps) in [
        (Event::Press, &click),
        (Event::Press, &press),
        (Event::Press, &drag),
        (Event::Move, &drag),
        (Event::Release, &click),
        (Event::Release, &drag),
    ] {
        f.fail_at(event);
        let failed = f.input(&session, steps.clone())?;
        assert!(
            matches!(failed, Err(ToolError::InputFailed { sent: true, .. })),
            "{event:?} {steps}: {failed:?}"
        );
        assert!(f.is_neutral(), "{event:?} {steps}");
    }
    f.assert_usable(&session)
}

/// A modifier counts in its own press, and is gone after one that fails.
#[test]
fn a_modifier_comes_before_its_key() -> Checked {
    let mut f = Fixture::patient()?;
    let session = f.session()?;
    let a = f.id(&session, "A")?;
    // So that the runtime no longer works the modifiers out by itself.
    f.ui.native_modifiers(Modifiers::default())?;
    f.input(&session, json!([{ "do": "click", "id": a }]))??;
    f.events();
    let steps = json!([
        { "do": "key_down", "key": "Shift", "id": a },
        { "do": "key_up", "key": "Shift" },
    ]);
    f.input(&session, steps.clone())??;
    let shift = |down, modifiers| ("A", Event::Key(KeyCode::ShiftLeft, down, modifiers));
    assert_eq!(
        f.events(),
        [shift(true, SHIFT), shift(false, Modifiers::default())]
    );
    for (down, modifiers) in [(true, SHIFT), (false, Modifiers::default())] {
        f.fail_at(Event::Key(KeyCode::ShiftLeft, down, modifiers));
        let failed = f.input(&session, steps.clone())?;
        assert!(matches!(failed, Err(ToolError::InputFailed { .. })));
        assert!(f.is_neutral(), "{down}");
    }
    f.assert_usable(&session)
}

/// The second press of a double click does not reach what took the place of the
/// target after the first.
#[test]
fn a_double_click_stops_when_its_target_is_replaced() -> Checked {
    let mut f = Fixture::patient()?;
    let session = f.session()?;
    let old = f.id(&session, "Old")?;
    let generation = f.generation.clone();
    f.act(move |_, event| match event {
        Event::Release => generation.set(1),
        _ => Ok(()),
    });
    let twice = json!([{ "do": "click", "id": old, "count": 2 }]);
    assert_eq!(stopped(f.input(&session, twice)?)?, (0, "gone"));
    assert_eq!(f.events(), [("Old", Event::Press), ("Old", Event::Release)]);
    f.assert_usable(&session)
}

/// Nor does a drop reach what took the place of its destination.
#[test]
fn a_drag_is_cancelled_when_its_destination_goes_away() -> Checked {
    let mut f = Fixture::patient()?;
    let session = f.session()?;
    let (a, c) = (f.id(&session, "A")?, f.id(&session, "C")?);
    let shown = f.shown.clone();
    f.act(move |_, event| match event {
        Event::Move => shown.set(false),
        _ => Ok(()),
    });
    let drag = json!([{ "do": "drag", "id": a, "to_id": c }]);
    assert_eq!(stopped(f.input(&session, drag)?)?, (0, "gone"));
    assert!(!f.events().contains(&("A", Event::Release)));
    f.assert_usable(&session)
}

/// A key that moves the focus is not pressed again somewhere else.
#[test]
fn a_repeated_key_stays_with_its_component() -> Checked {
    let mut f = Fixture::patient()?;
    let session = f.session()?;
    let a = f.id(&session, "A")?;
    f.input(&session, json!([{ "do": "click", "id": a }]))??;
    f.events();
    let next = f.ui.children(&f.root)?[1].clone();
    f.act(move |cx, event| {
        if matches!(event, Event::Key(_, true, _)) {
            let next = next.clone();
            cx.defer(move |ui| ui.focus(&next))?;
        }
        Ok(())
    });
    let keys = json!([{ "do": "key", "key": "K", "id": a, "count": 2 }]);
    assert_eq!(stopped(f.input(&session, keys)?)?, (0, "not_focused"));
    // The other one hears the first key come up, as from a keyboard.
    let pressed =
        |(name, event): &(&str, Event)| *name == "B" && matches!(event, Event::Key(_, true, _));
    assert!(!f.events().iter().any(pressed));
    f.assert_usable(&session)
}

/// A person who has pressed the very same control is told from the session.
#[test]
fn a_person_can_take_over_the_same_control() -> Checked {
    let mut f = Fixture::patient()?;
    let session = f.session()?;
    let a = f.id(&session, "A")?;
    let held = f.input(&session, json!([{ "do": "press", "id": a }]))??;
    let at = &held["steps"][0]["at"];
    let side = |index: usize| at[index].as_f64().unwrap_or_default() as f32;
    let at = Point::new(side(0), side(1))?;
    f.ui.clear_focus();
    let person = |kind| PointerEvent::new(at, kind);
    let button = PointerButton::Primary;
    f.ui.pointer_input(person(PointerKind::Press(button)))?;
    let release = json!([{ "do": "release" }]);
    assert_eq!(refused(f.input(&session, release)?)?, "interrupted");
    assert!(
        f.ui.button_presses().contains_key(&button),
        "the person holds it"
    );
    assert!(f.ui.interaction_state().pointer_captured);
    f.ui.pointer_input(person(PointerKind::Release(button)))?;
    f.assert_usable(&session)
}

/// A key of a person's ends the hold. Ending it cancels all input, so that key
/// has to be pressed again; the one that is down does nothing more.
#[test]
fn a_persons_key_ends_what_is_held() -> Checked {
    let mut f = Fixture::patient()?;
    let session = f.session()?;
    let a = f.id(&session, "A")?;
    f.input(&session, json!([{ "do": "press", "id": a }]))??;
    f.ui.key_input(KeyCode::KeyJ, KeyAction::Press)?;
    let moved = json!([{ "do": "move", "by": [5, 0] }]);
    assert_eq!(refused(f.input(&session, moved)?)?, "interrupted");
    f.events();
    f.ui.key_input(KeyCode::KeyJ, KeyAction::Repeat)?;
    f.ui.key_input(KeyCode::KeyJ, KeyAction::Release)?;
    let pressed = |(_, event): &(&str, Event)| matches!(event, Event::Key(_, true, _));
    assert!(!f.events().iter().any(pressed));
    f.assert_usable(&session)
}

/// What one session has lost does not keep another one out.
#[test]
fn a_lost_hold_blocks_nobody() -> Checked {
    let mut f = Fixture::patient()?;
    let (session, other) = (f.session()?, f.session()?);
    let a = f.id(&session, "A")?;
    f.input(&session, json!([{ "do": "press", "id": a }]))??;
    f.ui.clear_focus();
    f.flush()?;
    f.assert_usable(&other)?;
    let release = json!([{ "do": "release" }]);
    assert_eq!(refused(f.input(&session, release)?)?, "nothing_held");
    Ok(())
}

/// Nothing wakes an idle interface after a hold has ended, however it did.
#[test]
fn a_hold_that_is_over_wakes_nobody() -> Checked {
    let hold = Duration::from_millis(100);
    let mut f = Fixture::new(Duration::from_secs(5), hold)?;
    let wakes = Arc::new(AtomicUsize::new(0));
    let count = wakes.clone();
    f.ui.set_wake_delivery(move || {
        count.fetch_add(1, Ordering::Relaxed);
        true
    });
    for end in ["expires", "fails", "closes"] {
        let session = f.session()?;
        let a = f.id(&session, "A")?;
        if end == "fails" {
            f.fail_at(Event::Press);
        }
        let pressed = f.input(&session, json!([{ "do": "press", "id": a }]))?;
        assert_eq!(pressed.is_err(), end == "fails");
        f.act(|_, _| Ok(()));
        if end == "closes" {
            session.close();
        }
        let started = Instant::now();
        while !f.is_neutral() {
            assert!(started.elapsed() < Duration::from_secs(5), "{end}");
            f.flush()?;
            std::thread::sleep(Duration::from_millis(1));
        }
        // A reminder that was on its way.
        std::thread::sleep(hold * 2);
        f.flush()?;
        let before = wakes.load(Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(600));
        assert_eq!(wakes.load(Ordering::Relaxed), before, "{end}");
    }
    Ok(())
}

/// The caller of a press that took too long does not know that it holds
/// something, so it does not.
#[test]
fn a_press_without_an_answer_is_let_go_of() -> Checked {
    let timeout = Duration::from_millis(100);
    let mut f = Fixture::new(timeout, Duration::from_secs(3600))?;
    let session = f.session()?;
    let a = f.id(&session, "A")?;
    f.act(|_, event| {
        if event == Event::Press {
            std::thread::sleep(Duration::from_millis(300));
        }
        Ok(())
    });
    let press = json!([{ "do": "press", "id": a }]);
    let answer = f.input(&session, press)?;
    assert_eq!(
        answer,
        Err(ToolError::OutcomeUnknown { completed: Some(0) })
    );
    let started = Instant::now();
    while !f.is_neutral() {
        assert!(started.elapsed() < Duration::from_secs(5));
        f.flush()?;
    }
    assert!(!f.events().contains(&("A", Event::Release)));
    Ok(())
}

/// Nor does one that was cancelled between two of its steps.
#[test]
fn a_cancelled_call_lets_go() -> Checked {
    let mut f = Fixture::patient()?;
    let session = f.session()?;
    let a = f.id(&session, "A")?;
    let steps = json!({ "steps": [
        { "do": "key_down", "key": "Shift" },
        { "do": "click", "id": a },
        // Waits until it is no double click.
        { "do": "click", "id": a },
    ] });
    let call = session.call("ui_input", steps);
    let started = Instant::now();
    while !f.log.borrow().contains(&("A", Event::Release)) {
        assert!(started.elapsed() < Duration::from_secs(5));
        f.flush()?;
    }
    call.cancel();
    assert_eq!(call.wait(), Err(ToolError::Cancelled));
    let started = Instant::now();
    while !f.is_neutral() {
        assert!(started.elapsed() < Duration::from_secs(5));
        f.flush()?;
    }
    let presses = f.events();
    let presses = presses.iter().filter(|(_, event)| *event == Event::Press);
    assert_eq!(presses.count(), 1, "the other click never came");
    f.assert_usable(&session)
}

/// A click elsewhere in between does not make two clicks one again.
#[test]
fn a_click_is_told_from_the_one_before_the_last() -> Checked {
    let mut f = Fixture::new(Duration::from_secs(10), Duration::from_secs(3600))?;
    let session = f.session()?;
    let (a, b) = (f.id(&session, "A")?, f.id(&session, "B")?);
    // A click that has to wait would wait for ever, so it is told why.
    f.stopped = Some(f.started.elapsed());
    let click = |id: &Value, button: &str| json!([{ "do": "click", "id": id, "button": button }]);
    f.input(&session, click(&a, "primary"))??;
    f.input(&session, click(&b, "primary"))??;
    // Another button is another click, so it does not have to wait.
    f.input(&session, click(&a, "secondary"))??;
    let again = f.input(&session, click(&a, "primary"))?;
    assert_eq!(refused(again)?, "too_soon");
    f.stopped = None;
    f.input(&session, click(&a, "primary"))??;
    Ok(())
}

/// A running application too can carry out several things at the same time, such
/// as a window for each. A click that has to wait then waits a little longer.
#[test]
fn a_click_waits_for_a_clock_that_is_slow_to_move() -> Checked {
    let mut f = Fixture::new(Duration::from_secs(10), Duration::from_secs(3600))?;
    let session = f.session()?;
    let a = f.id(&session, "A")?;
    let steps = json!({ "steps": [{ "do": "click", "id": a }] });
    f.stopped = Some(f.started.elapsed());
    f.ask(&session, "ui_input", steps.clone())??;
    let mut call = session.call("ui_input", steps);
    // Asked at first, after about 500 ms and then every 100 ms.
    let until = Instant::now() + Duration::from_millis(560);
    while Instant::now() < until {
        f.flush()?;
        assert!(call.try_result().is_none());
        std::thread::sleep(Duration::from_micros(200));
    }
    f.stopped = None;
    let answer = loop {
        f.flush()?;
        if let Some(answer) = call.try_result() {
            break answer;
        }
        std::thread::sleep(Duration::from_micros(200));
    };
    answer?;
    let presses = f.events();
    let presses = presses.iter().filter(|(_, event)| *event == Event::Press);
    assert_eq!(presses.count(), 2);
    Ok(())
}

/// A click that may not take as long as it has to wait runs out of time.
#[test]
fn a_click_without_time_to_wait_expires() -> Checked {
    let mut f = Fixture::new(Duration::from_millis(450), Duration::from_secs(3600))?;
    let session = f.session()?;
    let started = Instant::now();
    // On a busy computer it takes more than one try.
    let a = loop {
        match f.id(&session, "A") {
            Err(_) if started.elapsed() < Duration::from_secs(20) => {}
            found => break found?,
        }
    };
    let click = || json!([{ "do": "click", "id": a }]);
    // The clock stands still from the first click on. A try that failed may have
    // clicked, so the next is long after it.
    let mut at = f.started.elapsed();
    loop {
        f.stopped = Some(at);
        match f.input(&session, click())? {
            Err(_) if started.elapsed() < Duration::from_secs(20) => at += Duration::from_secs(1),
            done => break drop(done?),
        }
    }
    let again = f.input(&session, click())?;
    assert_eq!(refused(again)?, "expired");
    Ok(())
}

/// A change that the answer has no room for is still one.
#[test]
fn a_change_at_the_end_of_a_long_text_counts() -> Checked {
    let mut f = Fixture::patient()?;
    let session = f.session()?;
    let notes = f.id(&session, "Notes")?;
    let steps = json!([
        { "do": "click", "id": notes },
        { "do": "key", "key": "End", "id": notes },
        { "do": "text", "id": notes, "text": "y" },
    ]);
    let answer = f
        .input(&session, steps)?
        .map_err(|error| error.to_string())?;
    assert!(f.notes.get()?.ends_with("xy"));
    assert_eq!(answer["steps"][2]["target_changed"], true, "{answer}");
    Ok(())
}

/// A dialog of the whole application stops keys and text in other windows, as it
/// stops presses.
#[test]
fn a_dialog_in_another_window_stops_keys() -> Checked {
    let mut f = Fixture::patient()?;
    let session = f.session()?;
    let notes = f.id(&session, "Notes")?;
    f.input(&session, json!([{ "do": "click", "id": notes }]))??;
    let anchor = f.ui.children(&f.root)?[5].clone();
    let main = f.ui.primary_window();
    let prepared =
        f.ui.prepare_detach(&anchor, NativeWindowOptions::new("Dialog")?)?;
    let detached = f.ui.commit_detach(prepared)?;
    f.ui.select_window(&main)?;
    f.dialog.open()?;
    f.flush()?;
    let info = f.ask(&session, "ui_info", Value::Null)??;
    assert_eq!(info["windows"][0].get("title"), None);
    assert_eq!(info["windows"][1]["title"], "Dialog");
    let before = f.notes.get()?;
    for step in [
        json!({ "do": "text", "id": notes, "text": "bypass" }),
        json!({ "do": "text", "text": "bypass" }),
        json!({ "do": "key", "key": "K", "id": notes }),
        json!({ "do": "key", "key": "K" }),
        json!({ "do": "key_down", "key": "Shift" }),
    ] {
        assert_eq!(
            refused(f.input(&session, json!([step]))?)?,
            "blocked",
            "{step}"
        );
    }
    assert_eq!(f.notes.get()?, before);
    // The dialog's own window takes them.
    let escape = json!([{ "do": "key", "key": "Escape", "window": detached.id() }]);
    let closed = f.input(&session, escape)??;
    assert_eq!(closed["steps"][0]["handled"], true);
    assert!(f.is_neutral());
    Ok(())
}

/// Only what the interface has given up can be told from what it refuses.
#[test]
fn a_stopped_step_says_what_stopped_it() {
    let refusal = InputRefusal::Gone;
    let error = ToolError::InputStopped {
        completed: 1,
        refusal,
    };
    let json = error.to_mcp_json();
    let error = &json["structuredContent"]["error"];
    assert_eq!(error["code"], "input_stopped");
    assert_eq!(
        (&error["reason"], &error["completed_steps"]),
        (&json!("gone"), &json!(1))
    );
}

/// Another button is a person's, although the one that is held stays down.
#[test]
fn a_person_can_take_over_with_another_button() -> Checked {
    let mut f = Fixture::patient()?;
    let session = f.session()?;
    let a = f.id(&session, "A")?;
    for button in [PointerButton::Secondary, PointerButton::Other(7)] {
        let pressed = f.input(&session, json!([{ "do": "press", "id": a }]))??;
        let at = &pressed["steps"][0]["at"];
        let side = |index: usize| at[index].as_f64().unwrap_or_default() as f32;
        let at = Point::new(side(0), side(1))?;
        f.ui.pointer_input(PointerEvent::new(at, PointerKind::Press(button)))?;
        f.events();
        let moved = f.input(&session, json!([{ "do": "move", "by": [5, 0] }]))?;
        assert_eq!(refused(moved)?, "interrupted", "{button:?}");
        assert!(!f.events().contains(&("A", Event::Move)));
        f.ui.pointer_input(PointerEvent::new(at, PointerKind::Release(button)))?;

        // Also one that a person holds beside every control.
        let beside = Point::new(399.0, 299.0)?;
        f.ui.pointer_input(PointerEvent::new(beside, PointerKind::Press(button)))?;
        let click = f.input(&session, json!([{ "do": "click", "id": a }]))?;
        assert_eq!(refused(click)?, "input_held", "{button:?}");
        f.ui.pointer_input(PointerEvent::new(beside, PointerKind::Release(button)))?;
    }
    f.assert_usable(&session)
}

/// Work that leads to more work can move the focus long after it was asked for.
#[test]
fn a_key_waits_until_the_focus_has_come_to_rest() -> Checked {
    fn later(ui: &mut Runtime, rounds: usize, focus: WidgetId) -> Result<(), RuntimeError> {
        match rounds {
            0 => ui.focus(&focus),
            _ => ui.defer(move |ui| later(ui, rounds - 1, focus)).map(drop),
        }
    }
    let mut f = Fixture::patient()?;
    let session = f.session()?;
    let a = f.id(&session, "A")?;
    let b = f.ui.find(&f.root, &["b"])?.ok_or("no B")?;
    for rounds in 1..6 {
        f.input(&session, json!([{ "do": "click", "id": a }]))??;
        f.events();
        let key = json!({ "steps": [{ "do": "key", "key": "K", "id": a }] });
        let mut call = session.call("ui_input", key);
        // It is in the queue.
        while f.ui.next_deadline().is_none_or(|due| due > f.ui.now()) {
            std::thread::yield_now();
        }
        later(&mut f.ui, rounds, b.clone())?;
        let answer = loop {
            f.flush()?;
            if let Some(answer) = call.try_result() {
                break answer.map(|output| output.structured);
            }
        };
        assert_eq!(refused(answer)?, "not_focused", "{rounds}");
        assert!(f.events().is_empty(), "{rounds}");
    }
    f.assert_usable(&session)
}

/// The interface can go on without tools, and with other ones.
#[test]
fn a_host_that_goes_lets_go() -> Checked {
    let mut f = Fixture::patient()?;
    let session = f.session()?;
    let a = f.id(&session, "A")?;
    let hold = json!([
        { "do": "key_down", "key": "Shift" },
        { "do": "press", "id": a },
    ]);
    f.input(&session, hold)??;
    assert!(!f.is_neutral());
    let options = ToolOptions::new("Next", HostKind::Headless);
    f.tools = ToolHost::attach(&mut f.ui, options)?;
    let started = Instant::now();
    while !f.is_neutral() {
        assert!(started.elapsed() < Duration::from_secs(5));
        f.flush()?;
    }
    assert!(!f.events().contains(&("A", Event::Release)));
    Ok(())
}

/// What one session meets is not another's fault.
#[test]
fn a_failing_step_leaves_the_hold_of_another_session() -> Checked {
    let mut f = Fixture::patient()?;
    let (holder, other) = (f.session()?, f.session()?);
    let (a, b) = (f.id(&holder, "A")?, f.id(&holder, "B")?);
    f.input(&holder, json!([{ "do": "press", "id": a }]))??;
    f.broken.set(true)?;
    let failed = f.input(&other, json!([{ "do": "click", "id": b }]))?;
    let unsent = matches!(failed, Err(ToolError::InputFailed { sent: false, .. }));
    assert!(unsent, "{failed:?}");
    f.broken.set(false)?;
    f.input(&holder, json!([{ "do": "release" }]))??;
    let events = f.events();
    assert!(events.iter().all(|(name, _)| *name == "A"), "{events:?}");
    assert_eq!(events.last(), Some(&("A", Event::Release)));
    f.assert_usable(&other)
}

/// A click that was meant with a modifier does not come without it.
#[test]
fn a_step_that_waits_does_not_outlive_what_is_held() -> Checked {
    let mut f = Fixture::new(Duration::from_secs(5), Duration::from_millis(100))?;
    let session = f.session()?;
    let a = f.id(&session, "A")?;
    let steps = json!([
        { "do": "click", "id": a },
        { "do": "key_down", "key": "Shift" },
        { "do": "click", "id": a },
    ]);
    let click = f.input(&session, steps)?;
    assert_eq!(refused(click)?, "interrupted");
    let presses = f.events();
    let presses = presses.iter().filter(|(_, event)| *event == Event::Press);
    assert_eq!(presses.count(), 1);
    f.assert_usable(&session)
}
