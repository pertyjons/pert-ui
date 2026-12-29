//! Carries out input on the UI thread, one step at a time.
//!
//! A step looks at the interface as it is now, checks that the input would
//! reach its target, and only then sends anything. Between two steps nothing is
//! held, except what a session holds on purpose with `press` and `key_down`. The
//! [`Operator`] owns that and lets go of it after an error, when its time is up
//! or when the session closes.

mod hand;
mod hold;
mod keys;
mod probe;

use crate::{InputRefusal, session::SessionShared, ticket::Ticket};
use hand::{Grasp, Hand};
use hold::{Grip, Held};
pub(crate) use hold::{Holding, Watch};
pub(crate) use keys::{HeldKey, Key, held_keys, modifiers};
use pert_ui::{
    Capacity, ClickCounter, GeometryError, Mailbox, Modifiers, NativeWindowId, Point,
    PointerButton, PressTarget, RevealOutcome, Runtime, RuntimeError, SetNumberOutcome, UiSender,
    WidgetId,
    host::HostIntegration,
    inspection::{
        ComponentInspection, Detail, InspectionQuery, Selector, SemanticAction, SemanticItem,
        Semantics,
    },
};
pub(crate) use probe::{Found, Probe, Reached, Subject, components, find as probe, reaches};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{Arc, mpsc::Sender},
    time::{Duration, Instant},
};

/// How many moves a drag makes on its way.
const DRAG_MOVES: u8 = 8;

/// Where in a component the pointer goes.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Place {
    /// The middle of what is in view.
    Middle,
    /// Fractions of the component's width and height.
    At([f32; 2]),
    /// The middle of a row that the component draws itself.
    Item {
        index: Option<usize>,
        name: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Aim {
    pub(crate) id: u64,
    pub(crate) place: Place,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Destination {
    /// Logical pixels from the start.
    By([f32; 2]),
    /// A place in the dragged or in another component.
    Place(Aim),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Action {
    Click {
        aim: Aim,
        button: PointerButton,
        count: u8,
        modifiers: Modifiers,
    },
    Hover(Aim),
    Drag {
        aim: Aim,
        to: Destination,
        modifiers: Modifiers,
    },
    Scroll {
        aim: Aim,
        by: [f32; 2],
        modifiers: Modifiers,
    },
    Key {
        key: Key,
        count: u8,
        focus: Option<u64>,
        window: Option<u64>,
    },
    Text {
        text: String,
        focus: Option<u64>,
        window: Option<u64>,
    },
    Reveal(u64),
    SetValue {
        id: u64,
        number: f64,
    },
    /// Presses a button and keeps it down, for the steps that follow.
    Press {
        aim: Aim,
        button: PointerButton,
    },
    Move(Destination),
    Release,
    /// Lets go of everything without completing it.
    Cancel,
    KeyDown {
        keys: Vec<HeldKey>,
        focus: Option<u64>,
        window: Option<u64>,
    },
    KeyUp(Vec<HeldKey>),
}

impl Action {
    /// The component that the step names.
    pub(crate) const fn target(&self) -> Option<u64> {
        match self {
            Self::Click { aim, .. }
            | Self::Hover(aim)
            | Self::Drag { aim, .. }
            | Self::Scroll { aim, .. }
            | Self::Press { aim, .. } => Some(aim.id),
            Self::Key { focus, .. } | Self::Text { focus, .. } | Self::KeyDown { focus, .. } => {
                *focus
            }
            Self::SetValue { id, .. } | Self::Reveal(id) => Some(*id),
            Self::Move(_) | Self::Release | Self::Cancel | Self::KeyUp(_) => None,
        }
    }

    /// Whether the step continues what is held, wherever that is.
    const fn continues(&self) -> bool {
        matches!(
            self,
            Self::Move(_) | Self::Release | Self::Cancel | Self::KeyUp(_)
        )
    }

    /// Whether the step leaves something held.
    pub(crate) const fn holds(&self) -> bool {
        matches!(self, Self::Press { .. } | Self::KeyDown { .. })
    }

    /// Whether the step needs the pointer for itself.
    const fn points(&self) -> bool {
        matches!(
            self,
            Self::Click { .. }
                | Self::Hover(_)
                | Self::Drag { .. }
                | Self::Scroll { .. }
                | Self::Press { .. }
        )
    }

    /// The window of a step that names no component.
    const fn window(&self) -> Option<u64> {
        match self {
            Self::Key { window, .. } | Self::Text { window, .. } | Self::KeyDown { window, .. } => {
                *window
            }
            _ => None,
        }
    }
}

/// What a step did and what the interface looks like after it.
#[derive(Debug, Default)]
pub(crate) struct Done {
    /// The component that the input was expected to reach first.
    pub(crate) recipient: Option<ComponentInspection>,
    /// Where the pointer was first, in the window's logical pixels.
    pub(crate) at: Option<Point>,
    /// Whether a component or a command took any of the input; `None` for
    /// what does not report it.
    pub(crate) handled: Option<bool>,
    /// The component that the step is about.
    pub(crate) target: Option<u64>,
    pub(crate) before: Option<ComponentInspection>,
    pub(crate) after: Option<ComponentInspection>,
    pub(crate) focused: Option<ComponentInspection>,
    /// Whether the interface has more work to do at once.
    pub(crate) pending: bool,
    pub(crate) holding: Option<Holding>,
}

/// Why a step did not finish.
#[derive(Debug)]
pub(crate) enum Stop {
    /// Nothing was sent.
    Refused(InputRefusal),
    /// Nothing was sent: the press would join an earlier click. Try again when
    /// `wait` has passed.
    Later {
        wait: Duration,
        /// The interface's time when it said so.
        at: Duration,
        /// Whether the session holds something that the press was meant for.
        holding: bool,
    },
    /// The step was given up when some of it was done.
    Broken(InputRefusal),
    Failed {
        /// Whether some of the input was sent first.
        sent: bool,
        error: RuntimeError,
    },
}

impl From<InputRefusal> for Stop {
    fn from(refusal: InputRefusal) -> Self {
        Self::Refused(refusal)
    }
}

/// An error before any input was sent.
fn unsent(error: impl Into<RuntimeError>) -> Stop {
    Stop::Failed {
        sent: false,
        error: error.into(),
    }
}

/// What the UI thread is told.
pub(crate) enum Message {
    Step(Command),
    /// Something may have been held for too long, or by a session that closed.
    LetGo,
}

/// A step on its way to the UI thread.
pub(crate) struct Command {
    pub(crate) ticket: Ticket,
    pub(crate) action: Action,
    /// Whether it needs what the session held when it was tried before.
    pub(crate) holding: bool,
    pub(crate) reply: Sender<Result<Done, Stop>>,
}

struct Press {
    window: u64,
    at: Duration,
    point: Point,
    button: PointerButton,
}

/// The UI-thread end of every session's input.
struct Operator {
    /// The latest presses, which a later one must not join. A component counts
    /// its own, whatever is pressed elsewhere between them.
    pressed: Vec<Press>,
    /// What a session holds between its calls; one session at a time.
    held: Option<Held>,
}

/// What takes the steps on the UI thread. It outlives its host while something
/// is held, so that it can still be let go of.
#[derive(Default)]
pub(crate) struct Desk {
    mailbox: RefCell<Option<Mailbox<Message>>>,
    holding: Cell<bool>,
    ended: Cell<bool>,
}

impl Desk {
    /// Opens it for as long as the runtime lives, or until it has ended.
    pub(crate) fn open(
        ui: &mut Runtime,
        capacity: Capacity,
    ) -> Result<(Rc<Self>, UiSender<Message>), RuntimeError> {
        let desk = Rc::new(Self::default());
        let this = Rc::downgrade(&desk);
        let mut operator = Operator::new();
        let mailbox = ui.mailbox(capacity, move |ui, message| {
            let result = operator.run(ui, message);
            if let Some(desk) = this.upgrade() {
                desk.holding.set(operator.held.is_some());
                desk.close_if_done();
            }
            result
        })?;
        let sender = mailbox.sender();
        desk.mailbox.replace(Some(mailbox));
        ui.keep_alive(desk.clone());
        Ok((desk, sender))
    }

    /// Takes no more steps once nothing is held.
    pub(crate) fn end(&self) {
        self.ended.set(true);
        self.close_if_done();
    }

    fn close_if_done(&self) {
        if self.ended.get() && !self.holding.get() {
            let mailbox = self.mailbox.take();
            drop(mailbox);
        }
    }
}

impl Operator {
    const fn new() -> Self {
        Self {
            pressed: Vec::new(),
            held: None,
        }
    }

    /// Carries out a step unless it was cancelled or has expired. The caller
    /// hears of a refusal. The host hears of an error too, as it would if a
    /// person had caused it.
    fn run(&mut self, ui: &mut Runtime, message: Message) -> Result<(), RuntimeError> {
        let Message::Step(command) = message else {
            return self.let_go(ui);
        };
        let Command {
            ticket,
            action,
            holding,
            reply,
        } = command;
        if !ticket.start() {
            return Ok(());
        }
        let session = &ticket.session;
        let holds =
            |held: &Option<Held>| held.as_ref().is_some_and(|held| held.belongs_to(session));
        let (outcome, mut failure) = visit(ui, |ui| {
            let mut outcome = self.perform(ui, session, &action, holding);
            // Nobody continues what a caller holds that has given up. What
            // another session holds is not touched by what this one meets.
            let broken = matches!(outcome, Err(Stop::Failed { .. } | Stop::Broken(_)));
            let spoiled = holds(&self.held) && (broken || ticket.is_given_up());
            if self.renew(&session.host.watch, session) && !spoiled {
                if let Ok(done) = &mut outcome {
                    done.holding = self.held.as_ref().map(Held::describe);
                }
                return outcome;
            }
            // The error of the step is the one to report.
            let ended = self
                .end(ui)
                .map_err(|error| Stop::Failed { sent: true, error });
            outcome.and_then(|done| ended.map(|()| done))
        });
        if !ticket.finish() && holds(&self.held) {
            failure = failure.and(visit(ui, |ui| self.end(ui).map_err(unsent)).1);
        }
        // Without a receiver, the caller has given up.
        let _ = reply.send(outcome);
        failure
    }

    /// Gives what the session holds its full time again. Returns `false` when
    /// what is held is to be let go of, whoever holds it.
    fn renew(&mut self, watch: &Arc<Watch>, session: &Arc<SessionShared>) -> bool {
        let Some(held) = &mut self.held else {
            watch.set(None);
            return true;
        };
        if held.belongs_to(session) {
            held.until = Instant::now() + watch.timeout;
        }
        watch.set(Some(held.until));
        // After the reminder is set: a session that closes later hastens it.
        !held.is_over() && !held.is_given_up()
    }

    fn let_go(&mut self, ui: &mut Runtime) -> Result<(), RuntimeError> {
        let Some(held) = &self.held else {
            return Ok(());
        };
        // The reminder may have been for another session. It is set again before
        // the question, so that whoever closes after that can hasten it.
        if let Some(session) = held.session.upgrade() {
            session.host.watch.set(Some(held.until));
        }
        if held.is_over() || held.is_given_up() {
            return visit(ui, |ui| self.end(ui).map_err(unsent)).1;
        }
        Ok(())
    }

    /// Lets go of what is held, without completing it.
    fn end(&mut self, ui: &mut Runtime) -> Result<(), RuntimeError> {
        let Some(mut held) = self.held.take() else {
            return Ok(());
        };
        if let Some(session) = held.session.upgrade() {
            session.host.watch.set(None);
        }
        if select(ui, held.window).is_err() {
            // The button went with its window. Keys belong to no window.
            held.grasp.button = None;
        }
        if held.failed || held.remains(ui) {
            Hand::new(ui, held.grasp).abandon()?;
            ui.flush(ui.now())?;
        }
        Ok(())
    }

    fn perform(
        &mut self,
        ui: &mut Runtime,
        session: &Arc<SessionShared>,
        action: &Action,
        holding: bool,
    ) -> Result<Done, Stop> {
        // Asked in any case, since the answer is about calls before this one.
        let given_up = session.take_given_up();
        let over = |held: &Held| held.is_over() || (given_up && held.belongs_to(session));
        if self.held.as_ref().is_some_and(over) {
            self.end(ui).map_err(unsent)?;
        }
        let mut before = None;
        if let Some(held) = &self.held {
            let own = held.belongs_to(session);
            let (target, there) = (held.target, select(ui, held.window).is_ok());
            if there {
                // Pending changes can end it.
                ui.flush(ui.now()).map_err(unsent)?;
            }
            let intact = there && self.held.as_ref().is_some_and(|held| held.is_intact(ui));
            let cancel = own && *action == Action::Cancel;
            if cancel {
                before = target.and_then(|id| record(ui, id));
            }
            if cancel || !intact {
                self.end(ui).map_err(unsent)?;
            }
            if own && !intact && !cancel {
                return Err(InputRefusal::Interrupted.into());
            }
            if cancel {
                let seen = observe(ui, target)?;
                return Ok(Done { before, ..seen });
            }
        }
        let held = self.held.as_ref();
        if holding && !held.is_some_and(|held| held.belongs_to(session)) {
            // The time was up while the step waited.
            return Err(InputRefusal::Interrupted.into());
        }
        if held.is_some_and(|held| !held.belongs_to(session)) {
            return Err(InputRefusal::InputHeld.into());
        }
        if *action == Action::Cancel {
            let main = ui.primary_window().id();
            select(ui, main)?;
            return observe(ui, None);
        }
        if action.continues() && held.is_none() {
            return Err(InputRefusal::NothingHeld.into());
        }
        if held.is_some() && matches!(action, Action::SetValue { .. }) {
            return Err(InputRefusal::InputHeld.into());
        }
        if matches!(action, Action::SetValue { .. }) {
            // In all windows, as `Runtime::set_number` does. The component may
            // move to another one.
            ui.flush_windows(ui.now()).map_err(unsent)?;
        }
        let continued = held.filter(|_| action.continues());
        let target = action.target().or(continued.and_then(|held| held.target));
        let window = match (action.target(), continued) {
            (Some(id), _) => record(ui, id).ok_or(InputRefusal::Gone)?.window,
            (None, Some(held)) => held.window,
            (None, None) => action.window().unwrap_or_else(|| ui.primary_window().id()),
        };
        if held.is_some_and(|held| held.window != window) {
            return Err(InputRefusal::InputHeld.into());
        }
        select(ui, window)?;
        if self.held.is_none() {
            // Pending changes are part of what the step meets.
            ui.flush(ui.now()).map_err(unsent)?;
            neutral(ui)?;
        }
        let before = target.and_then(|id| record(ui, id));
        if let Some(id) = action.target() {
            let Some(found) = &before else {
                return Err(InputRefusal::Gone.into());
            };
            if found.window != window {
                // It moved to another window just now.
                return Err(InputRefusal::NotInView { id }.into());
            }
            if disabled(found) && !matches!(action, Action::Reveal(_) | Action::Hover(_)) {
                // One that was never shown does not know yet whether it is.
                return Err(match found.visible {
                    true => InputRefusal::Disabled { id },
                    false if matches!(action, Action::SetValue { .. }) => {
                        InputRefusal::Hidden { id }
                    }
                    false => InputRefusal::NotInView { id },
                }
                .into());
            }
        }
        if let Action::Reveal(id) = action {
            return reveal(ui, *id, before);
        }
        if let Action::SetValue { id, number } = action {
            return set_value(ui, *id, *number, before);
        }
        let grasp = self.held.as_ref().map(|held| held.grasp.clone());
        let mut hand = Hand::new(ui, grasp.unwrap_or_default());
        let sent = self.act(&mut hand, action);
        let handled = hand.handled;
        let grasp = hand.grasp;
        self.hold(session, window, action, grasp);
        self.grip(ui);
        if let (Some(held), Err(Stop::Failed { .. } | Stop::Broken(_))) = (&mut self.held, &sent) {
            held.failed = true;
        }
        let (recipient, at) = sent?.map_or((None, None), |hit| (hit.recipient, hit.point));
        let seen = observe(ui, target)?;
        self.grip(ui);
        Ok(Done {
            recipient,
            at,
            handled,
            before,
            ..seen
        })
    }

    /// Notes how the interface has taken what is held, also when that led to an
    /// error, so that it is recognized when it is let go of.
    fn grip(&mut self, ui: &Runtime) {
        if let Some(held) = &mut self.held {
            held.grip = Grip::read(ui);
        }
    }

    /// Remembers what is down after a step.
    fn hold(&mut self, session: &Arc<SessionShared>, window: u64, action: &Action, grasp: Grasp) {
        if grasp.is_empty() {
            self.held = None;
            return;
        }
        let held = self.held.get_or_insert_with(|| Held {
            session: Arc::downgrade(session),
            window,
            target: None,
            grasp: Grasp::default(),
            grip: Grip::default(),
            until: Instant::now(),
            failed: false,
        });
        held.grasp = grasp;
        // The keys are often for what is pressed, so that counts first.
        if matches!(action, Action::Press { .. }) || held.target.is_none() {
            held.target = action.target();
        }
    }

    fn act(&mut self, hand: &mut Hand<'_>, action: &Action) -> Result<Option<Hit>, Stop> {
        let down = |code| hand.grasp.keys.iter().any(|held| held.0 == code);
        let taken = match action {
            Action::Key { key, .. } => down(key.code),
            Action::KeyDown { keys, .. } => keys.iter().any(|key| down(key.0)),
            _ => action.points() && hand.grasp.button.is_some(),
        };
        if taken {
            return Err(InputRefusal::InputHeld.into());
        }
        match action {
            Action::Click {
                aim,
                button,
                count,
                modifiers,
            } => self.click(hand, aim, *button, *count, *modifiers),
            Action::Hover(aim) => approach(hand, aim, Contact::Pass).map(Some),
            Action::Drag { aim, to, modifiers } => self.drag(hand, aim, to, *modifiers),
            Action::Scroll { aim, by, modifiers } => scroll(hand, aim, *by, *modifiers),
            Action::Key {
                key, count, focus, ..
            } => type_key(hand, *key, *count, *focus),
            Action::Text { text, focus, .. } => type_text(hand, *focus, text),
            Action::Press { aim, button } => {
                let hit = self.reach(hand, aim, *button)?;
                self.note(hand.ui, hit.at, *button);
                hand.press(hit.at, *button)
                    .map_err(|error| hand.failed(error))?;
                Ok(Some(hit))
            }
            Action::Move(to) => {
                let (_, from) = hand.grasp.button.ok_or(InputRefusal::NothingHeld)?;
                let end = onward(hand.ui, from, to)?;
                glide(hand, from, end).map_err(|error| hand.failed(error))?;
                Ok(Some(Hit {
                    at: end,
                    point: Some(end),
                    recipient: None,
                }))
            }
            Action::Release => {
                let (_, at) = hand.grasp.button.ok_or(InputRefusal::NothingHeld)?;
                hand.release().map_err(|error| hand.failed(error))?;
                Ok(Some(Hit {
                    at,
                    point: Some(at),
                    recipient: None,
                }))
            }
            Action::KeyDown { keys, focus, .. } => {
                settle(hand)?;
                admits_keys(hand.ui)?;
                let recipient = key_recipient(hand.ui, *focus)?;
                for &key in keys {
                    hand.key_down(key).map_err(|error| hand.failed(error))?;
                }
                Ok(Some(keyed(recipient)))
            }
            Action::KeyUp(keys) => {
                if !keys.iter().all(|key| down(key.0)) {
                    return Err(InputRefusal::NothingHeld.into());
                }
                let recipient = key_recipient(hand.ui, None)?;
                for &key in keys.iter().rev() {
                    hand.key_up(key).map_err(|error| hand.failed(error))?;
                }
                Ok(Some(keyed(recipient)))
            }
            // These are done before this.
            Action::Cancel | Action::Reveal(_) | Action::SetValue { .. } => Ok(None),
        }
    }

    /// Refuses a press that a component would count together with an earlier
    /// one, as the second press of a double click.
    fn wait_for_single(
        &mut self,
        ui: &Runtime,
        point: Point,
        button: PointerButton,
    ) -> Result<(), Stop> {
        let (now, window) = (ui.now(), ui.current_window().id());
        let since = |press: &Press| now.saturating_sub(press.at);
        self.pressed
            .retain(|press| since(press) <= ClickCounter::DEFAULT_INTERVAL);
        let distance = ClickCounter::DEFAULT_DISTANCE.get();
        let joined = self.pressed.iter().filter(|press| {
            press.window == window
                && press.button == button
                && (press.point.x() - point.x()).abs() <= distance
                && (press.point.y() - point.y()).abs() <= distance
        });
        match joined.map(since).min() {
            None => Ok(()),
            Some(since) => {
                let left = ClickCounter::DEFAULT_INTERVAL - since;
                Err(Stop::Later {
                    wait: left + Duration::from_millis(1),
                    at: now,
                    holding: self.held.is_some(),
                })
            }
        }
    }

    /// Moves the pointer to where a press is due that joins no earlier one.
    fn reach(
        &mut self,
        hand: &mut Hand<'_>,
        aim: &Aim,
        button: PointerButton,
    ) -> Result<Hit, Stop> {
        let planned = find(hand.ui, aim, Contact::Press)?;
        self.wait_for_single(hand.ui, planned.at, button)?;
        let hit = approach(hand, aim, Contact::Press)?;
        if hit.at != planned.at {
            self.wait_for_single(hand.ui, hit.at, button)?;
        }
        Ok(hit)
    }

    /// Remembers a press, just before it is sent.
    fn note(&mut self, ui: &Runtime, point: Point, button: PointerButton) {
        self.pressed.push(Press {
            window: ui.current_window().id(),
            at: ui.now(),
            point,
            button,
        });
    }

    fn click(
        &mut self,
        hand: &mut Hand<'_>,
        aim: &Aim,
        button: PointerButton,
        count: u8,
        modifiers: Modifiers,
    ) -> Result<Option<Hit>, Stop> {
        let hit = self.reach(hand, aim, button)?;
        hand.holding(modifiers, |hand| {
            for index in 0..count {
                // A modifier or an earlier click can have changed what is there.
                reached(hand.ui, aim, hit.at, Contact::Press)?;
                if index == 0 {
                    self.note(hand.ui, hit.at, button);
                }
                hand.click(hit.at, button)
                    .map_err(|error| hand.failed(error))?;
            }
            Ok(())
        })?;
        Ok(Some(hit))
    }

    fn drag(
        &mut self,
        hand: &mut Hand<'_>,
        aim: &Aim,
        to: &Destination,
        modifiers: Modifiers,
    ) -> Result<Option<Hit>, Stop> {
        let planned = find(hand.ui, aim, Contact::Press)?;
        // Before anything is sent, so that a wrong end refuses the whole drag.
        destination(hand.ui, aim, planned.at, to)?;
        let button = PointerButton::Primary;
        let hit = self.reach(hand, aim, button)?;
        let end = destination(hand.ui, aim, hit.at, to).map_err(|stop| hand.stopped(stop))?;
        hand.holding(modifiers, |hand| {
            reached(hand.ui, aim, hit.at, Contact::Press)?;
            self.note(hand.ui, hit.at, button);
            hand.press(hit.at, button)
                .and_then(|()| glide(hand, hit.at, end))
                .map_err(|error| hand.failed(error))?;
            if let Destination::Place(to) = to {
                takes_drop(hand.ui, to.id, end)?;
            }
            hand.release().map_err(|error| hand.failed(error))
        })?;
        Ok(Some(hit))
    }
}

fn reveal(ui: &mut Runtime, id: u64, before: Option<ComponentInspection>) -> Result<Done, Stop> {
    // It is there, so only a drag preview is not found. That cannot be moved to.
    let target = ui.find_inspected(id);
    let target = target.ok_or(InputRefusal::NotRevealed { id })?;
    let outcome = match ui.reveal(&target) {
        Ok(outcome) => outcome,
        // Its window is hidden, which only the application can change.
        Err(RuntimeError::Hidden) => {
            return Err(Stop::Broken(InputRefusal::NotRevealed { id }));
        }
        Err(error) => return Err(Stop::Failed { sent: true, error }),
    };
    match outcome {
        RevealOutcome::Unmounted => return Err(Stop::Broken(InputRefusal::Gone)),
        // Containers on the way that did open stay open.
        RevealOutcome::Refused(_) => {
            return Err(Stop::Broken(InputRefusal::NotRevealed { id }));
        }
        _ => {}
    }
    observe(ui, Some(id)).map(|seen| Done { before, ..seen })
}

/// Sets a number without the pointer or the focus, as one edit.
fn set_value(
    ui: &mut Runtime,
    id: u64,
    number: f64,
    before: Option<ComponentInspection>,
) -> Result<Done, Stop> {
    let target = ui.find_inspected(id).ok_or(InputRefusal::Gone)?;
    let refusal = match ui.set_number(&target, number) {
        Ok(SetNumberOutcome::Set) => {
            return observe(ui, Some(id)).map(|seen| Done { before, ..seen });
        }
        Ok(SetNumberOutcome::NotOffered) => InputRefusal::NoNumber { id },
        Ok(SetNumberOutcome::Refused) => InputRefusal::NumberRefused { id },
        Ok(_) => {
            let semantics = before.and_then(|before| before.details.semantics);
            match semantics {
                Some(semantics) if semantics.read_only => InputRefusal::ReadOnly { id },
                _ => InputRefusal::BeingEdited { id },
            }
        }
        Err(RuntimeError::Hidden) => InputRefusal::Hidden { id },
        Err(RuntimeError::ModalBlocked) => match ui.blocking_dialog(&target).map_err(unsent)? {
            Some(dialog) => InputRefusal::Blocked {
                by: ui.inspection_id(&dialog).map_err(unsent)?,
            },
            None => InputRefusal::NotRevealed { id },
        },
        Err(error) => return Err(Stop::Failed { sent: true, error }),
    };
    Err(refusal.into())
}

/// Checks that `id` is still there and that a drop would not go to another
/// component when the button is released `at` a point. It may have made room
/// for what is dragged, and what it is in may take the drop for it.
fn takes_drop(ui: &Runtime, id: u64, at: Point) -> Result<(), Stop> {
    let window = ui.current_window();
    let there = record(ui, id);
    if !there.is_some_and(|there| there.visible && there.window == window.id()) {
        return Err(InputRefusal::Gone.into());
    }
    let drag = ui.inspect().drag;
    let drag = drag.filter(|drag| drag.accepted.is_some());
    let state = ui.interaction_state();
    let by = match drag.and_then(|drag| drag.target) {
        Some(target) => target,
        // What has the pointer gets the release, or a drag that nobody takes ends.
        None if state.pointer_captured || state.dragging => return Ok(()),
        None => match ui.press_target(&window, at) {
            // What was pressed did not take the pointer, so the release goes to
            // whatever is here.
            Ok(PressTarget::Component(hit)) => ui.inspection_id(&hit).map_err(unsent)?,
            // Something opened on the way. It hides what the release would reach.
            Ok(PressTarget::Dismisses(surface) | PressTarget::Blocked { surface, .. }) => {
                ui.inspection_id(&surface).map_err(unsent)?
            }
            _ => return Ok(()),
        },
    };
    let is_in = |inner, outer| lineage(ui, inner).iter().any(|record| record.id == outer);
    if is_in(by, id) || is_in(id, by) {
        Ok(())
    } else {
        Err(InputRefusal::Covered { by }.into())
    }
}

/// The most rounds of work, each caused by the one before, to wait for.
const ROUNDS: usize = 16;

/// Carries out what is pending in every window, and what that leads to, as a
/// key does before it looks for its recipient. What is checked after this holds
/// when the key is sent. An interface that never comes to rest takes keys too,
/// so after so many rounds the focus is taken to be where it stays.
fn settle(hand: &mut Hand<'_>) -> Result<(), Stop> {
    for _ in 0..ROUNDS {
        let settled = hand.ui.flush_windows(hand.ui.now()).map(drop);
        settled.map_err(|error| hand.failed(error))?;
        let due = hand.ui.next_deadline();
        if due.is_none_or(|due| due > hand.ui.now()) {
            break;
        }
    }
    Ok(())
}

/// Where a pointer step goes and what takes it there.
struct Hit {
    at: Point,
    /// `at` for a pointer step, nothing for a key.
    point: Option<Point>,
    recipient: Option<ComponentInspection>,
}

pub(crate) fn record(ui: &Runtime, id: u64) -> Option<ComponentInspection> {
    let query = InspectionQuery::components(Selector::id(id)).detail(Detail::Semantics);
    ui.query(&query).components.pop()
}

/// A component and its ancestors, from the inside out.
fn lineage(ui: &Runtime, id: u64) -> Vec<ComponentInspection> {
    let mut chain = Vec::new();
    let mut next = Some(id);
    while let Some(found) = next.and_then(|id| record(ui, id)) {
        next = found.parent;
        chain.push(found);
    }
    chain
}

fn disabled(record: &ComponentInspection) -> bool {
    let semantics = record.details.semantics.as_ref();
    semantics.is_some_and(|semantics| semantics.disabled)
}

/// Whether a component offers actions of its own, other than scrolling.
pub(crate) fn operable(record: &ComponentInspection) -> bool {
    record.details.semantics.as_ref().is_some_and(|semantics| {
        let mut actions = semantics.actions.iter();
        actions.any(|action| *action != SemanticAction::Scroll)
    })
}

/// Runs `act`, which may select another window, and selects the present one
/// again if it is still there. The second result is what the host should hear.
fn visit<T>(
    ui: &mut Runtime,
    act: impl FnOnce(&mut Runtime) -> Result<T, Stop>,
) -> (Result<T, Stop>, Result<(), RuntimeError>) {
    let selected = ui.current_window();
    let outcome = act(ui);
    let restored = if ui.current_window() != selected && ui.contains_window(&selected) {
        ui.select_window(&selected)
    } else {
        Ok(())
    };
    let failure = match &outcome {
        Err(Stop::Failed { error, .. }) => Err(error.clone()),
        _ => Ok(()),
    };
    (outcome, failure.and(restored))
}

fn select(ui: &mut Runtime, window: u64) -> Result<(), Stop> {
    let windows: Vec<NativeWindowId> = ui.native_windows();
    let found = windows.iter().find(|found| found.id() == window);
    let found = found.ok_or(InputRefusal::Gone)?;
    ui.select_window(found).map_err(unsent)
}

/// Refuses to mix with input that a person or another program holds.
fn neutral(ui: &Runtime) -> Result<(), Stop> {
    let keyboard = ui.keyboard();
    let state = ui.interaction_state();
    let held = keyboard.pressed().next().is_some()
        || keyboard.modifiers() != Modifiers::default()
        || state.pointer_captured
        || !ui.button_presses().is_empty()
        || state.dragging;
    if held {
        return Err(InputRefusal::InputHeld.into());
    }
    Ok(())
}

/// The row a step names, if it is there and both its place and name fit. What
/// conceals its content does not tell which rows it has.
fn item<'a>(
    record: &'a ComponentInspection,
    index: Option<usize>,
    name: Option<&str>,
) -> Option<&'a SemanticItem> {
    let semantics = record.details.semantics.as_ref()?;
    if semantics.protected {
        return None;
    }
    let items = &semantics.items;
    let named = |item: &&SemanticItem| name.is_none() || item.name.as_deref() == name;
    match index {
        Some(index) => items.get(index).filter(named),
        None => {
            let mut found = items.iter().filter(named);
            // A name that several rows share points out none.
            found.next().filter(|_| found.next().is_none())
        }
    }
}

/// The point `aim` means, if it is in view.
fn locate(record: &ComponentInspection, place: &Place) -> Result<Point, Stop> {
    let id = record.id;
    let hidden = InputRefusal::NotInView { id };
    let bounds = record.details.box_model.border_box;
    let (Some(bounds), true) = (bounds, record.visible) else {
        return Err(hidden.into());
    };
    let [left, top, width, height] = record.details.validation.clip.unwrap_or(bounds);
    let (right, bottom) = (left + width, top + height);
    if width <= 0.0 || height <= 0.0 {
        return Err(hidden.into());
    }
    let (x, y) = match place {
        Place::Middle => (left + width / 2.0, top + height / 2.0),
        Place::At([across, down]) => {
            let [x, y, width, height] = bounds;
            (x + width * across, y + height * down)
        }
        Place::Item { index, name } => {
            let item = item(record, *index, name.as_deref());
            let item = item.ok_or(InputRefusal::NoSuchItem { id })?;
            let [x, y, width, height] = item.bounds.ok_or(hidden.clone())?;
            // The middle of what is in view of the row.
            let across = x.max(left) + (x + width).min(right);
            let down = y.max(top) + (y + height).min(bottom);
            let point = (across / 2.0, down / 2.0);
            let inside = (x..=x + width).contains(&point.0) && (y..=y + height).contains(&point.1);
            if !inside {
                return Err(hidden.into());
            }
            point
        }
    };
    if !(left..=right).contains(&x) || !(top..=bottom).contains(&y) {
        return Err(hidden.into());
    }
    // The far edges belong to the next component.
    let inward = |value: f32, low: f32, high: f32| value.min(high - 0.01).max(low);
    Point::new(inward(x, left, right), inward(y, top, bottom)).map_err(unsent)
}

/// What the pointer does at a point.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Contact {
    /// Presses, which the innermost control takes.
    Press,
    /// Hovers, scrolls or drops, which controls inside the target let through.
    Pass,
}

/// Finds the point `aim` means and checks what the pointer would reach there.
fn find(ui: &Runtime, aim: &Aim, contact: Contact) -> Result<Hit, Stop> {
    let target = record(ui, aim.id).ok_or(InputRefusal::Gone)?;
    let at = locate(&target, &aim.place)?;
    reached(ui, aim, at, contact)
}

/// Checks that the pointer would reach the target of `aim` at `at`.
fn reached(ui: &Runtime, aim: &Aim, at: Point, contact: Contact) -> Result<Hit, Stop> {
    let target = record(ui, aim.id).ok_or(InputRefusal::Gone)?;
    if let Place::Item { index, name } = &aim.place {
        // Another row can have come in its place since it was found.
        let item = item(&target, *index, name.as_deref());
        let item = item.ok_or(InputRefusal::NoSuchItem { id: aim.id })?;
        let is_there = item.bounds.is_some_and(|[x, y, width, height]| {
            (x..=x + width).contains(&at.x()) && (y..=y + height).contains(&at.y())
        });
        if !is_there {
            return Err(InputRefusal::NotInView { id: aim.id }.into());
        }
        if contact == Contact::Press && item.disabled {
            return Err(InputRefusal::Disabled { id: aim.id }.into());
        }
    }
    let window = ui.current_window();
    let reached = match ui.press_target(&window, at) {
        Ok(reached) => reached,
        Err(RuntimeError::Hidden) => return Err(InputRefusal::NotInView { id: aim.id }.into()),
        Err(error) => return Err(unsent(error)),
    };
    let number = |id: &WidgetId| ui.inspection_id(id).map_err(unsent);
    let hit = match &reached {
        PressTarget::Component(hit) => number(hit)?,
        PressTarget::Captured(_) | PressTarget::Drag(_) => {
            return Err(InputRefusal::InputHeld.into());
        }
        PressTarget::Dismisses(surface) => {
            let by = number(surface)?;
            return Err(InputRefusal::WouldDismiss { by }.into());
        }
        PressTarget::Blocked { surface, .. } => {
            let by = number(surface)?;
            return Err(InputRefusal::Blocked { by }.into());
        }
        PressTarget::Nothing => return Err(InputRefusal::NotInView { id: aim.id }.into()),
    };
    let mut path = lineage(ui, hit);
    let Some(depth) = path.iter().position(|record| record.id == aim.id) else {
        return Err(InputRefusal::Covered { by: hit }.into());
    };
    path.truncate(depth);
    if contact == Contact::Press
        && let Some(part) = path.iter().chain([&target]).find(|record| disabled(record))
    {
        return Err(InputRefusal::Disabled { id: part.id }.into());
    }
    // The middle of a control with a control inside is a guess, and may be the
    // wrong one of the two. An exact place is the caller's choice.
    if contact == Contact::Press
        && aim.place == Place::Middle
        && operable(&target)
        && let Some(inner) = path.iter().find(|record| operable(record))
    {
        return Err(InputRefusal::Covered { by: inner.id }.into());
    }
    let recipient = path.into_iter().next().unwrap_or(target);
    Ok(Hit {
        at,
        point: Some(at),
        recipient: Some(recipient),
    })
}

/// Moves the pointer to a target, and looks again, since what the pointer
/// passes may change under it.
fn approach(hand: &mut Hand<'_>, aim: &Aim, contact: Contact) -> Result<Hit, Stop> {
    let first = find(hand.ui, aim, contact)?;
    hand.move_to(first.at).map_err(|error| hand.failed(error))?;
    let hit = find(hand.ui, aim, contact).map_err(|stop| hand.stopped(stop))?;
    if hit.at != first.at {
        hand.move_to(hit.at).map_err(|error| hand.failed(error))?;
        return reached(hand.ui, aim, hit.at, contact);
    }
    Ok(hit)
}

/// Moves the pointer in small steps, as a hand does.
fn glide(hand: &mut Hand<'_>, from: Point, to: Point) -> Result<(), RuntimeError> {
    for step in 1..=DRAG_MOVES {
        let part = f32::from(step) / f32::from(DRAG_MOVES);
        let between = |from: f32, to: f32| from + (to - from) * part;
        let point = Point::new(between(from.x(), to.x()), between(from.y(), to.y()))?;
        hand.move_to(if step == DRAG_MOVES { to } else { point })?;
    }
    Ok(())
}

/// Where the pointer goes from `from` while a button is down. What is held has
/// the pointer, so what covers the place does not matter.
fn onward(ui: &Runtime, from: Point, to: &Destination) -> Result<Point, Stop> {
    let end = match to {
        Destination::By([x, y]) => Point::new(from.x() + x, from.y() + y).map_err(unsent)?,
        Destination::Place(to) => {
            let target = record(ui, to.id).ok_or(InputRefusal::Gone)?;
            if target.window != ui.current_window().id() {
                return Err(InputRefusal::OutsideWindow.into());
            }
            locate(&target, &to.place)?
        }
    };
    within_window(ui, end)
}

fn within_window(ui: &Runtime, end: Point) -> Result<Point, Stop> {
    let window = ui.viewport();
    let inside =
        (0.0..window.width()).contains(&end.x()) && (0.0..window.height()).contains(&end.y());
    if !inside {
        return Err(InputRefusal::OutsideWindow.into());
    }
    Ok(end)
}

/// Where a drag that starts at `from` ends.
fn destination(ui: &Runtime, aim: &Aim, from: Point, to: &Destination) -> Result<Point, Stop> {
    let end = match to {
        Destination::By([x, y]) => Point::new(from.x() + x, from.y() + y).map_err(unsent)?,
        // A control follows the pointer over itself.
        Destination::Place(to) if to.id == aim.id => {
            let target = record(ui, to.id).ok_or(InputRefusal::Gone)?;
            locate(&target, &to.place)?
        }
        Destination::Place(to) => {
            let target = record(ui, to.id).ok_or(InputRefusal::Gone)?;
            if target.window != ui.current_window().id() {
                return Err(InputRefusal::OutsideWindow.into());
            }
            find(ui, to, Contact::Pass)?.at
        }
    };
    within_window(ui, end)
}

fn scroll(
    hand: &mut Hand<'_>,
    aim: &Aim,
    by: [f32; 2],
    modifiers: Modifiers,
) -> Result<Option<Hit>, Stop> {
    let by = Point::new(by[0], by[1]).map_err(unsent)?;
    let hit = approach(hand, aim, Contact::Pass)?;
    hand.holding(modifiers, |hand| {
        reached(hand.ui, aim, hit.at, Contact::Pass)?;
        hand.scroll(hit.at, by).map_err(|error| hand.failed(error))
    })?;
    Ok(Some(hit))
}

/// The focused component, if it is `id` or inside it.
fn focus_in(ui: &Runtime, id: u64) -> Result<ComponentInspection, Stop> {
    let missing = InputRefusal::NotFocused { id };
    let focused = ui.focused().ok_or(missing.clone())?;
    let mut path = lineage(ui, ui.inspection_id(&focused).map_err(unsent)?);
    if !path.iter().any(|record| record.id == id) {
        return Err(missing.into());
    }
    Ok(path.swap_remove(0))
}

fn keyed(recipient: Option<ComponentInspection>) -> Hit {
    Hit {
        at: Point::default(),
        point: None,
        recipient,
    }
}

/// Refuses keys and text in a window that waits for a dialog in another one.
/// The runtime says so of every point that is outside the dialog.
fn admits_keys(ui: &Runtime) -> Result<(), Stop> {
    let window = ui.current_window();
    let Ok(PressTarget::Blocked { surface, .. }) = ui.press_target(&window, Point::default())
    else {
        return Ok(());
    };
    let by = ui.inspection_id(&surface).map_err(unsent)?;
    match record(ui, by) {
        Some(dialog) if dialog.window != window.id() => Err(InputRefusal::Blocked { by }.into()),
        _ => Ok(()),
    }
}

/// The component that a key goes to first, which must be in `focus` if given.
fn key_recipient(ui: &Runtime, focus: Option<u64>) -> Result<Option<ComponentInspection>, Stop> {
    match focus {
        Some(id) => focus_in(ui, id).map(Some),
        None => focused(ui).map_err(unsent),
    }
}

fn type_key(
    hand: &mut Hand<'_>,
    key: Key,
    count: u8,
    focus: Option<u64>,
) -> Result<Option<Hit>, Stop> {
    settle(hand)?;
    admits_keys(hand.ui)?;
    let recipient = key_recipient(hand.ui, focus)?;
    hand.holding(key.modifiers, |hand| {
        for _ in 0..count {
            // An earlier one, or a modifier, can have moved the focus.
            if let Some(id) = focus {
                settle(hand)?;
                focus_in(hand.ui, id)?;
            }
            hand.tap(key).map_err(|error| hand.failed(error))?;
        }
        Ok(())
    })?;
    Ok(Some(keyed(recipient)))
}

fn type_text(hand: &mut Hand<'_>, focus: Option<u64>, text: &str) -> Result<Option<Hit>, Stop> {
    settle(hand)?;
    admits_keys(hand.ui)?;
    let editor = key_recipient(hand.ui, focus)?.ok_or(InputRefusal::NothingFocused)?;
    let id = focus.unwrap_or(editor.id);
    if disabled(&editor) {
        return Err(InputRefusal::Disabled { id }.into());
    }
    let semantics = editor.details.semantics.as_ref();
    let is = |state: fn(&Semantics) -> bool| semantics.is_some_and(state);
    if is(|semantics| semantics.read_only) {
        return Err(InputRefusal::ReadOnly { id }.into());
    }
    // A number at rest has no editor before the first characters, and one that
    // conceals its text does not tell of it.
    let edits = |hand: &Hand<'_>| hand.ui.interaction_state().text_input_active;
    let active = edits(hand);
    if !active && !is(|semantics| semantics.actions.contains(&SemanticAction::SetValue)) {
        return Err(InputRefusal::NotAnEditor { id }.into());
    }
    let concealed = is(|semantics| semantics.protected);
    let to = hand.ui.focused();
    let to = to.ok_or(InputRefusal::NotFocused { id })?;
    if !hand.text(&to, text).map_err(|error| hand.failed(error))? {
        return Err(InputRefusal::NotFocused { id }.into());
    }
    if !active && !concealed {
        let begun = hand.ui.flush(hand.ui.now()).map(drop);
        begun.map_err(|error| hand.failed(error))?;
        let begun = edits(hand) && focus_in(hand.ui, id).is_ok();
        // One without an editor may have taken the text all the same.
        let same = || record(hand.ui, editor.id).is_some_and(|now| now.details == editor.details);
        if !begun && same() {
            hand.note(false);
        }
    }
    Ok(Some(keyed(Some(editor))))
}

fn focused(ui: &Runtime) -> Result<Option<ComponentInspection>, RuntimeError> {
    let focused = ui.focused().map(|id| ui.inspection_id(&id)).transpose()?;
    Ok(focused.and_then(|id| record(ui, id)))
}

/// Brings the interface up to date and reads what the step led to.
fn observe(ui: &mut Runtime, target: Option<u64>) -> Result<Done, Stop> {
    let failed = |error| Stop::Failed { sent: true, error };
    ui.flush(ui.now()).map_err(failed)?;
    Ok(Done {
        target,
        after: target.and_then(|id| record(ui, id)),
        focused: focused(ui).map_err(failed)?,
        pending: ui.has_command_requests() || ui.next_deadline().is_some_and(|due| due <= ui.now()),
        ..Done::default()
    })
}

impl From<GeometryError> for Stop {
    fn from(error: GeometryError) -> Self {
        unsent(error)
    }
}
