//! Input recorded by what it was aimed at and replayed in a fresh interface.
use crate::{
    Checked,
    fixture::*,
    gestures::{abandon, across},
    placement::*,
};
use pert_ui::{Capacity, ProfileOperation, UiSender, prelude::*, testing::*};
use std::{cell::RefCell, rc::Rc};

/// A component by what stays the same in a fresh interface. Component and
/// window numbers do not, so a trace cannot hold them.
#[derive(Clone, Debug, PartialEq)]
pub enum Name {
    /// Its key path.
    Path(Vec<String>),
    /// Its role and the name a person reads.
    Labelled(SemanticRole, String),
}
impl Name {
    fn path(path: &[&str]) -> Self {
        Self::Path(path.iter().map(|&key| key.to_owned()).collect())
    }
    fn selector(&self) -> Selector {
        match self {
            Self::Path(path) => Selector::Path(path.clone()),
            Self::Labelled(role, name) => Selector::semantic(*role, Some(name.clone())),
        }
    }
}

/// A component and the window it was in.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    name: Name,
    /// The key path of the view whose detached window it was in, `None` for
    /// the main window.
    detached: Option<Vec<String>>,
}

/// One recorded step. Fractions are of the component's width, halfway down.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Presses the primary button on a component.
    Press(Place, f32),
    /// Moves the pointer to a component in view. Whether something covers it
    /// is checked for presses only.
    Move(Place, f32),
    /// Moves the held pointer to a point of its window, whatever is there.
    MoveTo([f32; 2]),
    /// Releases the held button where the pointer is.
    Release,
    /// Presses and releases a key while the component has focus. The key may
    /// be used before it reaches the component, as Tab is to move focus.
    Key(Place, KeyCode),
    /// Types into the component, which has focus.
    Text(Place, String),
    /// Something was typed into the component, which conceals it or does not
    /// say whether it does. Neither the text nor its length is recorded.
    Concealed(Place),
}

/// Why a step was refused. No input was sent for it, except that
/// [`Self::NotDelivered`] is known only afterwards.
#[derive(Clone, Debug, PartialEq)]
pub enum Refused {
    Missing(Name),
    Ambiguous(Name, usize),
    /// It is not in the window it was recorded in.
    MissingWindow(Name),
    /// It is not entirely in view.
    NotInView(Name),
    /// Something else, or nothing, took the input.
    NotDelivered(Name),
    /// The keyboard would go to another component.
    NotFocused(Name),
    /// The button or key is already held, or the step leaves the window the
    /// button is held in.
    Held,
    /// The step needs a held button.
    NotHeld,
    /// The trace leaves out what was typed, or would type readable text into a
    /// component that conceals it now.
    Concealed(Name),
    /// The trace ended with the button held. The gesture was abandoned, which
    /// also drops keys the caller held.
    Unfinished,
    /// An earlier step failed, so a trace would not show what was sent.
    Broken,
}
impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the step was refused: {self:?}")
    }
}
impl std::error::Error for Refused {}

/// Whether a component says that it shows what is typed into it.
fn readable(component: &ComponentInspection) -> bool {
    let semantics = component.details.semantics.as_ref();
    semantics.is_some_and(|semantics| !semantics.protected)
}

/// Sends steps to an interface. A failed step, and dropping the player while it
/// holds the button, abandon the gesture. The window of the last step stays
/// selected.
struct Player<'a> {
    ui: &'a mut Runtime,
    at: Point,
    /// The window the button was pressed in. Each window keeps its own
    /// buttons, so the rest of the gesture has to go there.
    held: Option<NativeWindowId>,
}
impl Drop for Player<'_> {
    fn drop(&mut self) {
        self.let_go();
    }
}
impl<'a> Player<'a> {
    fn new(ui: &'a mut Runtime) -> Self {
        Self {
            ui,
            at: Point::ZERO,
            held: None,
        }
    }
    /// Abandons the gesture, if there is one.
    fn let_go(&mut self) {
        // A window that has closed holds nothing.
        if let Some(window) = self.held.take()
            && self.ui.select_window(&window).is_ok()
        {
            abandon(self.ui, self.at);
        }
    }
    /// The single component with this name.
    fn find(&self, name: &Name) -> Checked<ComponentInspection> {
        let query = InspectionQuery::components(name.selector()).detail(Detail::Full);
        let mut found = self.ui.query(&query).components;
        match (found.pop(), found.len()) {
            (Some(component), 0) => Ok(component),
            (None, _) => Err(Refused::Missing(name.clone()).into()),
            (Some(_), more) => Err(Refused::Ambiguous(name.clone(), more + 1).into()),
        }
    }
    /// The path of the view whose detached window `component` is in.
    fn detached(&self, component: &ComponentInspection) -> Checked<Option<Vec<String>>> {
        if component.window == self.ui.primary_window().id() {
            return Ok(None);
        }
        let query = InspectionQuery::components(Selector::Window(component.window));
        let mut views = self.ui.query(&query).components.into_iter();
        let view = views.find(|view| view.presentation_parent.is_none());
        let path = view.and_then(|view| view.path);
        Ok(Some(path.ok_or("the detached view has no key path")?))
    }
    fn place(&self, name: Name) -> Checked<Place> {
        let detached = self.detached(&self.find(&name)?)?;
        Ok(Place { name, detached })
    }
    /// Finds the component at `place` and selects its window, which a held
    /// button has to stay in.
    fn enter(&mut self, place: &Place) -> Checked<ComponentInspection> {
        let component = self.find(&place.name)?;
        let missing = || Refused::MissingWindow(place.name.clone());
        if place.detached != self.detached(&component)? {
            return Err(missing().into());
        }
        let mut windows = self.ui.native_windows().into_iter();
        let window = windows
            .find(|window| window.id() == component.window)
            .ok_or_else(missing)?;
        if self.held.as_ref().is_some_and(|held| *held != window) {
            return Err(Refused::Held.into());
        }
        self.ui.select_window(&window)?;
        Ok(component)
    }
    /// Enters `place` and puts the pointer on the component.
    fn aim(&mut self, place: &Place, fraction: f32) -> Checked<ComponentInspection> {
        let component = self.enter(place)?;
        if placement(&component) != Placement::InView {
            return Err(Refused::NotInView(place.name.clone()).into());
        }
        self.at = across(&component, fraction)?;
        Ok(component)
    }
    /// Enters `place` and checks that the keyboard goes to the component.
    fn focused(&mut self, place: &Place) -> Checked<ComponentInspection> {
        let component = self.enter(place)?;
        match self.ui.focused() {
            Some(focused) if self.ui.inspection_id(&focused)? == component.id => Ok(component),
            _ => Err(Refused::NotFocused(place.name.clone()).into()),
        }
    }
    /// Selects the window the button is held in, which the application may
    /// have left since the last step.
    fn holding(&mut self) -> Checked {
        let window = self.held.as_ref().ok_or(Refused::NotHeld)?;
        Ok(self.ui.select_window(window)?)
    }
    fn pointer(&mut self, kind: PointerKind) -> Checked {
        self.ui.pointer_input(PointerEvent::new(self.at, kind))?;
        Ok(())
    }
    /// Presses and releases `code`, and reports who received the press.
    fn tap(&mut self, code: KeyCode) -> Checked<Delivery> {
        if self.ui.keyboard().pressed().any(|held| held == code) {
            return Err(Refused::Held.into());
        }
        let pressed = observe(self.ui, ProfileOperation::KeyInput, |ui| {
            ui.key_input(code, KeyAction::Press).map(|_| ())
        });
        // The key is down even when a callback failed.
        let released = self.ui.key_input(code, KeyAction::Release);
        match (pressed, released) {
            (Ok(pressed), Ok(_)) => Ok(pressed),
            (Err(error), Ok(_)) => Err(error),
            (Ok(_), Err(error)) => Err(error.into()),
            (Err(press), Err(release)) => Err(format!("press: {press}; release: {release}").into()),
        }
    }
    /// Sends `step`; a step that fails abandons the gesture it was part of.
    fn apply(&mut self, step: &Step) -> Checked {
        let sent = self.send(step);
        if sent.is_err() {
            self.let_go();
        }
        sent
    }
    fn send(&mut self, step: &Step) -> Checked {
        Driver::new(self.ui).settle()?;
        match step {
            Step::Press(place, fraction) => {
                if self.held.is_some() {
                    return Err(Refused::Held.into());
                }
                let component = self.aim(place, *fraction)?;
                self.held = Some(self.ui.current_window());
                let press = PointerKind::Press(PointerButton::Primary);
                if !deliver(self.ui, self.at, press)?.reached(&component) {
                    return Err(Refused::NotDelivered(place.name.clone()).into());
                }
            }
            Step::Move(place, fraction) => {
                self.aim(place, *fraction)?;
                self.pointer(PointerKind::Move)?;
            }
            Step::MoveTo([x, y]) => {
                self.holding()?;
                self.at = Point::new(*x, *y)?;
                self.pointer(PointerKind::Move)?;
            }
            Step::Release => {
                self.holding()?;
                // The runtime forgets the button even when a callback fails.
                self.held = None;
                self.pointer(PointerKind::Release(PointerButton::Primary))?;
            }
            Step::Key(place, code) => {
                let component = self.focused(place)?;
                let pressed = self.tap(*code)?;
                if !pressed.is_empty() && !pressed.reached(&component) {
                    return Err(Refused::NotDelivered(place.name.clone()).into());
                }
            }
            Step::Text(place, text) => {
                let component = self.focused(place)?;
                // Delivering text runs pending work first, which can still
                // move focus, so only the delivery itself tells where it went.
                let typed = observe(self.ui, ProfileOperation::TextInput, |ui| {
                    ui.text_input(text)
                })?;
                if !typed.reached(&component) {
                    return Err(Refused::NotDelivered(place.name.clone()).into());
                }
            }
            Step::Concealed(place) => return Err(Refused::Concealed(place.name.clone()).into()),
        }
        Driver::new(self.ui).settle()?;
        Ok(())
    }
}

/// Sends steps to an interface and writes them down.
///
/// It is for test data, not for what people type. A component has to keep
/// saying whether it conceals its input while a step is delivered: one that
/// conceals it only during the delivery is not noticed.
pub struct Recorder<'a> {
    player: Player<'a>,
    trace: Vec<Step>,
    broken: bool,
}
impl<'a> Recorder<'a> {
    pub fn new(ui: &'a mut Runtime) -> Self {
        Self {
            player: Player::new(ui),
            trace: Vec::new(),
            broken: false,
        }
    }
    /// The component at `path`, in the window it is in now.
    pub fn place(&self, path: &[&str]) -> Checked<Place> {
        self.player.place(Name::path(path))
    }
    /// Sends `step` and records it. After one that failed, possibly with some
    /// of its input sent, the recorder takes no more steps and has no trace.
    pub fn send(&mut self, step: Step) -> Checked {
        if self.broken {
            return Err(Refused::Broken.into());
        }
        // Typing is quoted only for a component that is readable both before
        // and after. `apply` makes sure that it was the one that got it.
        let quoted = |player: &Player<'_>| match &step {
            Step::Key(place, _) | Step::Text(place, _) => {
                player.find(&place.name).is_ok_and(|c| readable(&c))
            }
            _ => true,
        };
        let before = quoted(&self.player);
        self.broken = true;
        self.player.apply(&step)?;
        self.broken = false;
        let quote = before && quoted(&self.player);
        self.trace.push(match step {
            Step::Key(place, _) | Step::Text(place, _) if !quote => Step::Concealed(place),
            step => step,
        });
        Ok(())
    }
    /// Presses and releases on the component at `path`.
    fn click(&mut self, path: &[&str]) -> Checked {
        let place = self.place(path)?;
        self.send(Step::Press(place, 0.5))?;
        self.send(Step::Release)
    }
    /// The recorded steps, when they tell all that was sent.
    pub fn finish(self) -> Checked<Vec<Step>> {
        if self.broken {
            return Err(Refused::Broken.into());
        }
        if self.player.held.is_some() {
            return Err(Refused::Unfinished.into());
        }
        Ok(self.trace)
    }
}

/// Replays `trace`, stopping at the first step that is refused. A gesture the
/// trace does not finish is abandoned and reported. If focus moves while text
/// is delivered, the text has gone to the other component when the step is
/// refused, so a trace belongs in a fixture without real data.
pub fn replay(ui: &mut Runtime, trace: &[Step]) -> Checked {
    let mut player = Player::new(ui);
    for step in trace {
        if let Step::Key(place, _) | Step::Text(place, _) = step
            && !readable(&player.find(&place.name)?)
        {
            // It was readable when it was recorded.
            return Err(Refused::Concealed(place.name.clone()).into());
        }
        player.apply(step)?;
    }
    match player.held {
        Some(_) => Err(Refused::Unfinished.into()),
        None => Ok(()),
    }
}

/// The reason a step or a replay was refused.
fn refusal<T>(result: Checked<T>) -> Checked<Refused> {
    match result {
        Ok(_) => Err("nothing was refused".into()),
        Err(error) => Ok(*error.downcast::<Refused>()?),
    }
}

/// The component at `path` in the main window.
fn docked(path: &[&str]) -> Place {
    Place {
        name: Name::path(path),
        detached: None,
    }
}

/// The component at `path` in the monitor's own window.
fn detached(path: &[&str]) -> Place {
    Place {
        detached: Some(MONITOR.iter().map(|&key| key.to_owned()).collect()),
        ..docked(path)
    }
}

pub fn check() -> Checked {
    drags()?;
    refusals()?;
    windows()?;
    surfaces()?;
    typing()?;
    redirected_typing()
}

/// The drags of the gesture check give the same values in a fresh interface.
fn drags() -> Checked {
    let cancelled = [
        Step::Press(docked(LEVEL), 0.5),
        Step::Move(docked(LEVEL), 0.9),
        Step::MoveTo([600.0, 380.0]),
        Step::Key(docked(LEVEL), KeyCode::Escape),
        Step::Release,
    ];
    let released = [
        Step::Press(docked(LEVEL), 0.5),
        Step::Move(docked(LEVEL), 0.8),
        Step::Release,
    ];
    let mut fixture = Fixture::new(Cover::None)?;
    let start = fixture.level()?;
    let mut recorder = Recorder::new(&mut fixture.ui);
    for step in cancelled.iter().chain(&released) {
        recorder.send(step.clone())?;
    }
    let trace = recorder.finish()?;
    let recorded = fixture.level()?;
    assert_ne!(recorded, start);

    let mut fresh = Fixture::new(Cover::None)?;
    let (first, second) = trace.split_at(cancelled.len());
    replay(&mut fresh.ui, first)?;
    assert_eq!(fresh.level()?, start, "the first drag was cancelled");
    replay(&mut fresh.ui, second)?;
    assert_eq!(fresh.level()?, recorded);
    Ok(())
}

/// A refused step sends nothing, also in the middle of a drag.
fn refusals() -> Checked {
    let mut fixture = Fixture::new(Cover::None)?;
    let start = fixture.level()?;
    let shared = Place {
        name: Name::Labelled(SemanticRole::NumberInput, "Gain".to_owned()),
        detached: None,
    };
    let gone = docked(&["main", "gone"]);
    for (last, expected) in [
        (
            Some(Step::Move(gone.clone(), 0.5)),
            Refused::Missing(gone.name),
        ),
        (
            Some(Step::Move(shared.clone(), 0.5)),
            Refused::Ambiguous(shared.name, 2),
        ),
        (
            Some(Step::Move(docked(RELEASE), 0.5)),
            Refused::NotInView(Name::path(RELEASE)),
        ),
        (
            Some(Step::Text(docked(COMMENT), "lost".to_owned())),
            Refused::NotFocused(Name::path(COMMENT)),
        ),
        (Some(Step::Press(docked(GAIN), 0.5)), Refused::Held),
        (None, Refused::Unfinished),
    ] {
        let mut trace = vec![
            Step::Press(docked(LEVEL), 0.5),
            Step::Move(docked(LEVEL), 0.9),
        ];
        trace.extend(last);
        let stopped = refusal(replay(&mut fixture.ui, &trace))?;
        assert_eq!(stopped, expected);
        let slider = component(&fixture.ui, LEVEL)?;
        let later = across(&slider, 0.1)?;
        Driver::new(&mut fixture.ui).pointer(later, PointerKind::Move)?;
        assert_eq!(
            fixture.level()?,
            start,
            "nothing is held after {expected:?}"
        );
    }
    assert_eq!(fixture.comment.get()?, "");
    let stopped = refusal(replay(&mut fixture.ui, &[Step::Release]))?;
    assert_eq!(stopped, Refused::NotHeld);

    // The cover got the press, so a recording of it is not continued.
    let mut covered = Fixture::new(Cover::TakesPointer)?;
    let mut recorder = Recorder::new(&mut covered.ui);
    let sent = recorder.send(Step::Press(docked(LEVEL), 0.5));
    assert_eq!(refusal(sent)?, Refused::NotDelivered(Name::path(LEVEL)));
    assert_eq!(refusal(recorder.send(Step::Release))?, Refused::Broken);
    assert_eq!(refusal(recorder.finish())?, Refused::Broken);

    // Keys the caller holds are left alone.
    let ui = &mut fixture.ui;
    ui.key_input(KeyCode::ShiftLeft, KeyAction::Press)?;
    let shift = [
        Step::Press(docked(COMMENT), 0.5),
        Step::Release,
        Step::Key(docked(COMMENT), KeyCode::ShiftLeft),
    ];
    assert_eq!(refusal(replay(ui, &shift))?, Refused::Held);
    assert_eq!(ui.keyboard().pressed().count(), 1);
    ui.key_input(KeyCode::ShiftLeft, KeyAction::Release)?;
    Ok(())
}

/// A component is looked for in the window it was recorded in, and a drag
/// stays in its window.
fn windows() -> Checked {
    let mut recorded = Fixture::new(Cover::None)?;
    recorded.detach_monitor()?;
    let mut recorder = Recorder::new(&mut recorded.ui);
    recorder.click(MONITOR_GAIN)?;
    recorder.send(Step::Key(detached(MONITOR_GAIN), KeyCode::End))?;
    let trace = recorder.finish()?;
    let mut docked_monitor = Fixture::new(Cover::None)?;
    let ui = &mut docked_monitor.ui;
    let missing = Refused::MissingWindow(Name::path(MONITOR_GAIN));
    assert_eq!(refusal(replay(ui, &trace))?, missing);
    // Also when the field has focus, for a trace of keys alone.
    let field = middle(&component(ui, MONITOR_GAIN)?)?;
    press_at(ui, field)?;
    assert_eq!(refusal(replay(ui, &trace[2..]))?, missing);
    let mut fresh = Fixture::new(Cover::None)?;
    fresh.detach_monitor()?;
    replay(&mut fresh.ui, &trace)?;
    assert!(component(&fresh.ui, MONITOR_GAIN)?.focused);

    // From a drag in the detached window to a field in the main one.
    let start = fresh.level()?;
    let trace = [
        Step::Press(detached(LEVEL), 0.5),
        Step::Move(detached(LEVEL), 0.9),
        Step::Move(docked(GAIN), 0.5),
    ];
    assert_eq!(refusal(replay(&mut fresh.ui, &trace))?, Refused::Held);
    assert_eq!(fresh.level()?, start);
    replay(&mut fresh.ui, &[Step::Move(detached(LEVEL), 0.1)])?;
    assert_eq!(fresh.level()?, start);

    // The application selects another window in the middle of the drag. The
    // release still goes where the button is held.
    let main = fresh.ui.primary_window();
    let mut player = Player::new(&mut fresh.ui);
    player.apply(&trace[0])?;
    player.apply(&trace[1])?;
    player.ui.select_window(&main)?;
    player.apply(&Step::Release)?;
    drop(player);
    let (moved, preview) = fresh.level()?;
    assert!(moved > start.0 && preview.is_none());
    Ok(())
}

/// A press that only closes a popover is refused, and the next click works.
fn surfaces() -> Checked {
    let mut ui = crate::fixture::noto_runtime();
    ui.set_viewport(Viewport::new(400.0, 300.0, 1.0)?)?;
    let (open, clicks) = (ui.signal(true), ui.signal(0));
    let count = clicks.clone();
    let add = Button::new("Add", move |_| count.update(|clicks| *clicks += 1));
    let options = Popover::new(
        open.clone(),
        Element::new("anchor", Label::new("Options")),
        Element::new("content", Label::new("Nothing to choose")),
    );
    ui.mount_tree(Element::new(
        "main",
        Row::new([Element::new("options", options), Element::new("add", add)]),
    ))?;
    Driver::new(&mut ui).settle()?;
    let add = docked(&["main", "add"]);
    let click = [Step::Press(add.clone(), 0.5), Step::Release];
    let stopped = refusal(replay(&mut ui, &click))?;
    assert_eq!(stopped, Refused::NotDelivered(add.name));
    assert_eq!((open.get()?, clicks.get()?), (false, 0));
    replay(&mut ui, &click)?;
    assert_eq!(clicks.get()?, 1);
    Ok(())
}

/// Ordinary text is recorded. What a concealed field received is not.
fn typing() -> Checked {
    let mut fixture = Fixture::new(Cover::None)?;
    let mut recorder = Recorder::new(&mut fixture.ui);
    for (field, text) in [(COMMENT, "quiet"), (SECRET, "hunter2")] {
        recorder.click(field)?;
        recorder.send(Step::Text(docked(field), text.to_owned()))?;
    }
    let trace = recorder.finish()?;
    assert_eq!(fixture.secret.get()?, "hunter2");
    let written = format!("{trace:?}");
    assert!(written.contains("quiet") && !written.contains("hunter2"));
    let mut fresh = Fixture::new(Cover::None)?;
    let stopped = refusal(replay(&mut fresh.ui, &trace))?;
    assert_eq!(stopped, Refused::Concealed(Name::path(SECRET)));
    assert_eq!(fresh.comment.get()?, "quiet");

    // Text recorded while a field was readable is not typed into one that
    // conceals its input now.
    let readable_then = Step::Text(docked(SECRET), "quiet".to_owned());
    let stopped = refusal(replay(&mut fresh.ui, &[readable_then]))?;
    assert_eq!(stopped, Refused::Concealed(Name::path(SECRET)));
    assert_eq!(fresh.secret.get()?, "");

    // Tab moves focus and is given to no component.
    let mut fixture = Fixture::new(Cover::None)?;
    let mut recorder = Recorder::new(&mut fixture.ui);
    recorder.click(COMMENT)?;
    recorder.send(Step::Key(docked(COMMENT), KeyCode::Tab))?;
    let trace = recorder.finish()?;
    assert!(!component(&fixture.ui, COMMENT)?.focused);
    let mut fresh = Fixture::new(Cover::None)?;
    replay(&mut fresh.ui, &trace)?;
    assert!(!component(&fresh.ui, COMMENT)?.focused);

    // A password field focused in another window conceals nothing here.
    let mut fixture = Fixture::new(Cover::None)?;
    fixture.detach_monitor()?;
    let mut recorder = Recorder::new(&mut fixture.ui);
    recorder.click(SECRET)?;
    recorder.click(MONITOR_GAIN)?;
    let end = Step::Key(detached(MONITOR_GAIN), KeyCode::End);
    recorder.send(end.clone())?;
    assert_eq!(recorder.finish()?.pop(), Some(end));
    Ok(())
}

/// Text that a late focus change sends to the concealed field is not recorded
/// as text for the field that had focus.
fn redirected_typing() -> Checked {
    // `waves` flushes pass before focus moves: one is over before the text is
    // sent, and two reaches into its delivery.
    for waves in [1, 2] {
        let mut fixture = Fixture::new(Cover::None)?;
        let root = fixture.root.clone();
        let secret = Driver::new(&mut fixture.ui).find(&root, &SECRET[1..])?;
        let again: Rc<RefCell<Option<UiSender<u32>>>> = Rc::default();
        let sender = again.clone();
        let mailbox = fixture
            .ui
            .mailbox(Capacity::new(4)?, move |ui, left: u32| {
                if left <= 1 {
                    return ui.focus(&secret);
                }
                if let Some(sender) = sender.borrow().as_ref() {
                    sender.send(left - 1).map_err(|_| RuntimeError::Unmounted)?;
                }
                Ok(())
            })?;
        *again.borrow_mut() = Some(mailbox.sender());
        let mut recorder = Recorder::new(&mut fixture.ui);
        recorder.click(COMMENT)?;
        mailbox.sender().send(waves).map_err(|_| "mailbox")?;
        let sent = recorder.send(Step::Text(docked(COMMENT), "hunter2".to_owned()));
        let (expected, received) = if waves == 1 {
            (Refused::NotFocused(Name::path(COMMENT)), "")
        } else {
            (Refused::NotDelivered(Name::path(COMMENT)), "hunter2")
        };
        assert_eq!(refusal(sent)?, expected);
        assert_eq!(refusal(recorder.finish())?, Refused::Broken);
        assert_eq!(fixture.secret.get()?, received);
        assert_eq!(fixture.comment.get()?, "");
    }
    Ok(())
}
