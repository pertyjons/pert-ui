//! Carries out each step, and owns what a session holds between its calls.

use super::{
    Action, Aim, Command, Destination, Done, Message, Sent, Stop,
    aim::{Contact, Hit, approach, destination, find, glide, onward, reached, scroll, takes_drop},
    disabled,
    hand::{Grasp, Hand},
    hold::{Grip, Held, Watch},
    observe, record, select,
    typing::{admits_keys, key_recipient, settle, type_key, type_text},
    unsent, visit,
};
use crate::{InputRefusal, session::SessionShared};
use pert_ui::{
    ClickCounter, Modifiers, Point, PointerButton, RevealOutcome, Runtime, RuntimeError,
    SetNumberOutcome, host::HostIntegration, inspection::ComponentInspection,
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

struct Press {
    window: u64,
    at: Duration,
    point: Point,
    button: PointerButton,
}

/// The UI-thread end of every session's input.
pub(super) struct Operator {
    /// The latest presses, which a later one must not join. A component counts
    /// its own, whatever is pressed elsewhere between them.
    pressed: Vec<Press>,
    /// What a session holds between its calls; one session at a time.
    pub(super) held: Option<Held>,
}

impl Operator {
    pub(super) const fn new() -> Self {
        Self {
            pressed: Vec::new(),
            held: None,
        }
    }

    /// Carries out a step unless it was cancelled or has expired. The caller
    /// hears of a refusal. The host hears of an error too, as it would if a
    /// person had caused it.
    pub(super) fn run(&mut self, ui: &mut Runtime, message: Message) -> Result<(), RuntimeError> {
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
        if let Some(done) = self.meet_held(ui, session, action)? {
            return Ok(done);
        }
        let held = self.held.as_ref();
        let own = held.is_some_and(|held| held.belongs_to(session));
        if holding && !own {
            // The time was up while the step waited.
            return Err(InputRefusal::Interrupted.into());
        }
        if held.is_some() && !own {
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
        if matches!(action, Action::SetValue { .. }) {
            if held.is_some() {
                return Err(InputRefusal::InputHeld.into());
            }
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
        if action.target().is_some() {
            let found = before.as_ref().ok_or(InputRefusal::Gone)?;
            check_target(action, found, window)?;
        }
        match *action {
            Action::Reveal(id) => return reveal(ui, id, before),
            Action::SetValue { id, number } => return set_value(ui, id, number, before),
            _ => {}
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
        let Sent { recipient, at } = sent?;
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

    /// Brings what is held up to date. Lets go of it if it was interrupted, or if
    /// its session cancels it: then that is all the step does.
    fn meet_held(
        &mut self,
        ui: &mut Runtime,
        session: &Arc<SessionShared>,
        action: &Action,
    ) -> Result<Option<Done>, Stop> {
        let Some(held) = &self.held else {
            return Ok(None);
        };
        let (own, target) = (held.belongs_to(session), held.target);
        let there = select(ui, held.window).is_ok();
        if there {
            // Pending changes can end it.
            ui.flush(ui.now()).map_err(unsent)?;
        }
        if own && *action == Action::Cancel {
            let before = target.and_then(|id| record(ui, id));
            self.end(ui).map_err(unsent)?;
            return observe(ui, target).map(|seen| Some(Done { before, ..seen }));
        }
        if there && held.is_intact(ui) {
            return Ok(None);
        }
        self.end(ui).map_err(unsent)?;
        if own {
            return Err(InputRefusal::Interrupted.into());
        }
        Ok(None)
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

    fn act(&mut self, hand: &mut Hand<'_>, action: &Action) -> Result<Sent, Stop> {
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
            } => self
                .click(hand, aim, *button, *count, *modifiers)
                .map(Sent::from),
            Action::Hover(aim) => approach(hand, aim, Contact::Pass).map(Sent::from),
            Action::Drag { aim, to, modifiers } => {
                self.drag(hand, aim, to, *modifiers).map(Sent::from)
            }
            Action::Scroll { aim, by, modifiers } => {
                scroll(hand, aim, *by, *modifiers).map(Sent::from)
            }
            Action::Key {
                key, count, focus, ..
            } => type_key(hand, *key, *count, *focus),
            Action::Text { text, focus, .. } => type_text(hand, *focus, text),
            Action::Press { aim, button } => {
                let hit = self.reach(hand, aim, *button)?;
                self.note(hand.ui, hit.at, *button);
                hand.press(hit.at, *button)
                    .map_err(|error| hand.failed(error))?;
                Ok(hit.into())
            }
            Action::Move(to) => {
                let (_, from) = hand.grasp.button.ok_or(InputRefusal::NothingHeld)?;
                let end = onward(hand.ui, from, to)?;
                glide(hand, from, end).map_err(|error| hand.failed(error))?;
                Ok(Sent::at(end))
            }
            Action::Release => {
                let (_, at) = hand.grasp.button.ok_or(InputRefusal::NothingHeld)?;
                hand.release().map_err(|error| hand.failed(error))?;
                Ok(Sent::at(at))
            }
            Action::KeyDown { keys, focus, .. } => {
                settle(hand)?;
                admits_keys(hand.ui)?;
                let recipient = key_recipient(hand.ui, *focus)?;
                for &key in keys {
                    hand.key_down(key).map_err(|error| hand.failed(error))?;
                }
                Ok(Sent::to(recipient))
            }
            Action::KeyUp(keys) => {
                if !keys.iter().all(|key| down(key.0)) {
                    return Err(InputRefusal::NothingHeld.into());
                }
                let recipient = key_recipient(hand.ui, None)?;
                for &key in keys.iter().rev() {
                    hand.key_up(key).map_err(|error| hand.failed(error))?;
                }
                Ok(Sent::to(recipient))
            }
            // These are done before this.
            Action::Cancel | Action::Reveal(_) | Action::SetValue { .. } => Ok(Sent::default()),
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
    ) -> Result<Hit, Stop> {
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
        Ok(hit)
    }

    fn drag(
        &mut self,
        hand: &mut Hand<'_>,
        aim: &Aim,
        to: &Destination,
        modifiers: Modifiers,
    ) -> Result<Hit, Stop> {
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
        Ok(hit)
    }
}

/// Refuses a step whose target, as `found`, cannot take it in `window` now.
fn check_target(
    action: &Action,
    found: &ComponentInspection,
    window: u64,
) -> Result<(), InputRefusal> {
    let id = found.id;
    if found.window != window {
        // It moved to another window just now.
        return Err(InputRefusal::NotInView { id });
    }
    if !disabled(found) || matches!(action, Action::Reveal(_) | Action::Hover(_)) {
        return Ok(());
    }
    // One that was never shown does not know yet whether it is.
    Err(match (found.visible, action) {
        (true, _) => InputRefusal::Disabled { id },
        (false, Action::SetValue { .. }) => InputRefusal::Hidden { id },
        (false, _) => InputRefusal::NotInView { id },
    })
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
