//! Carries out input on the UI thread, one step at a time.
//!
//! A step looks at the interface as it is now, checks that the input would
//! reach its target, and only then sends anything. It lets go of every key and
//! button it pressed before it returns, also after an error, so nothing is held
//! while the interface waits for the next step.

mod hand;
mod keys;
mod probe;

use crate::{InputRefusal, call::Slot};
use hand::Hand;
pub(crate) use keys::{Key, modifiers};
use pert_ui::{
    ClickCounter, GeometryError, Modifiers, NativeWindowId, Point, PointerButton, PressTarget,
    RevealOutcome, Runtime, RuntimeError, WidgetId,
    host::HostIntegration,
    inspection::{
        ComponentInspection, Detail, InspectionQuery, Selector, SemanticAction, SemanticItem,
    },
};
pub(crate) use probe::{Found, Probe, Reached, Subject};
use std::{
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
        mpsc::Sender,
    },
    time::Duration,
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
        id: u64,
        text: String,
    },
    Reveal(u64),
}

impl Action {
    /// The component whose state the step is about.
    pub(crate) const fn target(&self) -> Option<u64> {
        match self {
            Self::Click { aim, .. }
            | Self::Hover(aim)
            | Self::Drag { aim, .. }
            | Self::Scroll { aim, .. } => Some(aim.id),
            Self::Key { focus, .. } => *focus,
            Self::Text { id, .. } | Self::Reveal(id) => Some(*id),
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
    pub(crate) before: Option<ComponentInspection>,
    pub(crate) after: Option<ComponentInspection>,
    pub(crate) focused: Option<ComponentInspection>,
    /// Whether the interface has more work to do at once.
    pub(crate) pending: bool,
}

/// Why a step did not finish.
#[derive(Debug)]
pub(crate) enum Stop {
    /// Nothing was sent.
    Refused(InputRefusal),
    /// Nothing was sent: the press would join an earlier click. Try again when
    /// this much time has passed.
    Later(Duration),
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

const QUEUED: u8 = 0;
const STARTED: u8 = 1;
const EXPIRED: u8 = 2;

/// Whether a queued step has started or has expired; it never does both.
#[derive(Clone, Debug, Default)]
pub(crate) struct Progress(Arc<AtomicU8>);

impl Progress {
    fn advance(&self, to: u8) -> bool {
        self.0
            .compare_exchange(QUEUED, to, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    fn start(&self) -> bool {
        self.advance(STARTED)
    }

    /// Keeps the step from ever starting. Fails when it has started.
    pub(crate) fn expire(&self) -> bool {
        self.advance(EXPIRED)
    }
}

/// A step on its way to the UI thread.
pub(crate) struct Command {
    pub(crate) action: Action,
    /// Settled when the call was cancelled or its session closed.
    pub(crate) call: Arc<Slot>,
    pub(crate) progress: Progress,
    pub(crate) reply: Sender<Result<Done, Stop>>,
}

struct Press {
    window: u64,
    at: Duration,
    point: Point,
}

/// The UI-thread end of every session's input.
pub(crate) struct Operator {
    /// The component below which others are found by their numbers.
    root: WidgetId,
    /// The latest press, which a later one must not join.
    pressed: Option<Press>,
}

impl Operator {
    pub(crate) const fn new(root: WidgetId) -> Self {
        Self {
            root,
            pressed: None,
        }
    }

    /// Carries out a step unless it was cancelled or has expired. The caller
    /// hears of a refusal. The host hears of an error too, as it would if a
    /// person had caused it.
    pub(crate) fn run(&mut self, ui: &mut Runtime, command: Command) -> Result<(), RuntimeError> {
        if command.call.is_settled() || !command.progress.start() {
            return Ok(());
        }
        let (outcome, failure) = visit(ui, |ui| self.perform(ui, &command.action));
        // Without a receiver, the caller has given up.
        let _ = command.reply.send(outcome);
        failure
    }

    fn perform(&mut self, ui: &mut Runtime, action: &Action) -> Result<Done, Stop> {
        let before = match action.target() {
            Some(id) => {
                let Some(found) = record(ui, id) else {
                    return Err(InputRefusal::Gone.into());
                };
                select(ui, found.window)?;
                // Pending changes are part of what the step meets.
                ui.flush(ui.now()).map_err(unsent)?;
                record(ui, id)
            }
            None => {
                let window = match action {
                    Action::Key {
                        window: Some(window),
                        ..
                    } => *window,
                    _ => ui.primary_window().id(),
                };
                select(ui, window)?;
                ui.flush(ui.now()).map_err(unsent)?;
                None
            }
        };
        if let Some(id) = action.target() {
            let Some(found) = &before else {
                return Err(InputRefusal::Gone.into());
            };
            if disabled(found) && !matches!(action, Action::Reveal(_) | Action::Hover(_)) {
                return Err(InputRefusal::Disabled { id }.into());
            }
        }
        neutral(ui)?;
        let mut hand = Hand::new(ui);
        let sent = match action {
            Action::Click {
                aim,
                button,
                count,
                modifiers,
            } => self.click(&mut hand, aim, *button, *count, *modifiers),
            Action::Hover(aim) => approach(&mut hand, aim, Contact::Pass).map(Some),
            Action::Drag { aim, to, modifiers } => self.drag(&mut hand, aim, to, *modifiers),
            Action::Scroll { aim, by, modifiers } => scroll(&mut hand, aim, *by, *modifiers),
            Action::Key {
                key, count, focus, ..
            } => type_key(&mut hand, *key, *count, *focus),
            Action::Text { id, text } => type_text(&mut hand, *id, text),
            Action::Reveal(id) => return self.reveal(ui, *id, before),
        };
        let (recipient, at) = sent?.map_or((None, None), |hit| (hit.recipient, hit.point));
        let handled = hand.handled;
        observe(ui, action.target()).map(|seen| Done {
            recipient,
            at,
            handled,
            before,
            ..seen
        })
    }

    /// Refuses a press that a component would count together with the previous
    /// one, as the second press of a double click.
    fn wait_for_single(&self, ui: &Runtime, point: Point) -> Result<(), Stop> {
        let Some(last) = &self.pressed else {
            return Ok(());
        };
        let distance = ClickCounter::DEFAULT_DISTANCE.get();
        let since = ui.now().saturating_sub(last.at);
        let joins = last.window == ui.current_window().id()
            && since <= ClickCounter::DEFAULT_INTERVAL
            && (last.point.x() - point.x()).abs() <= distance
            && (last.point.y() - point.y()).abs() <= distance;
        if joins {
            let left = ClickCounter::DEFAULT_INTERVAL - since;
            return Err(Stop::Later(left + Duration::from_millis(1)));
        }
        Ok(())
    }

    fn pressed(&mut self, ui: &Runtime, point: Point) {
        self.pressed = Some(Press {
            window: ui.current_window().id(),
            at: ui.now(),
            point,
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
        let planned = find(hand.ui, aim, Contact::Press)?;
        self.wait_for_single(hand.ui, planned.at)?;
        let hit = approach(hand, aim, Contact::Press)?;
        self.pressed(hand.ui, hit.at);
        hand.holding(modifiers, |hand| {
            for _ in 0..count {
                hand.press(hit.at, button)?;
                hand.release(hit.at, button)?;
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
        self.wait_for_single(hand.ui, planned.at)?;
        let hit = approach(hand, aim, Contact::Press)?;
        let end = destination(hand.ui, aim, hit.at, to).map_err(|stop| hand.moved(stop))?;
        self.pressed(hand.ui, hit.at);
        hand.holding(modifiers, |hand| {
            let button = PointerButton::Primary;
            hand.press(hit.at, button)?;
            for step in 1..=DRAG_MOVES {
                let part = f32::from(step) / f32::from(DRAG_MOVES);
                let between = |from: f32, to: f32| from + (to - from) * part;
                let point = Point::new(between(hit.at.x(), end.x()), between(hit.at.y(), end.y()))?;
                hand.move_to(if step == DRAG_MOVES { end } else { point })?;
            }
            hand.release(end, button)
        })?;
        Ok(Some(hit))
    }

    fn reveal(
        &self,
        ui: &mut Runtime,
        id: u64,
        before: Option<ComponentInspection>,
    ) -> Result<Done, Stop> {
        let target = self.resolve(ui, id).map_err(unsent)?;
        let target = target.ok_or(InputRefusal::OutsideRoot { id })?;
        let failed = |error| Stop::Failed { sent: true, error };
        match ui.reveal(&target).map_err(failed)? {
            RevealOutcome::Unmounted => return Err(InputRefusal::Gone.into()),
            RevealOutcome::Refused(_) => return Err(InputRefusal::NotRevealed { id }.into()),
            _ => {}
        }
        observe(ui, Some(id)).map(|seen| Done { before, ..seen })
    }

    /// The handle of the component that inspection numbers `id`, found below
    /// the root along the ancestors its record names.
    fn resolve(&self, ui: &Runtime, id: u64) -> Result<Option<WidgetId>, RuntimeError> {
        let root = ui.inspection_id(&self.root)?;
        let mut chain: Vec<_> = lineage(ui, id).iter().map(|record| record.id).collect();
        let Some(depth) = chain.iter().position(|&id| id == root) else {
            return Ok(None);
        };
        chain.truncate(depth);
        let mut found = self.root.clone();
        while let Some(id) = chain.pop() {
            let mut children = ui.children(&found)?.into_iter();
            let next = children.find(|child| ui.inspection_id(child) == Ok(id));
            let Some(next) = next else {
                return Ok(None);
            };
            found = next;
        }
        Ok(Some(found))
    }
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
fn operable(record: &ComponentInspection) -> bool {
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
        || state.pointer_buttons_claimed
        || state.dragging;
    if held {
        return Err(InputRefusal::InputHeld.into());
    }
    Ok(())
}

/// The row a step names, if it is there and both its place and name fit.
fn item<'a>(
    record: &'a ComponentInspection,
    index: Option<usize>,
    name: Option<&str>,
) -> Option<&'a SemanticItem> {
    let items = &record.details.semantics.as_ref()?.items;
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
            if item.disabled {
                return Err(InputRefusal::Disabled { id }.into());
            }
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
        && let Some(part) = path.iter().find(|record| disabled(record))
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
    let hit = find(hand.ui, aim, contact).map_err(|stop| hand.moved(stop))?;
    if hit.at != first.at {
        hand.move_to(hit.at).map_err(|error| hand.failed(error))?;
    }
    Ok(hit)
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
    let window = ui.viewport();
    let inside =
        (0.0..window.width()).contains(&end.x()) && (0.0..window.height()).contains(&end.y());
    if !inside {
        return Err(InputRefusal::OutsideWindow.into());
    }
    Ok(end)
}

fn scroll(
    hand: &mut Hand<'_>,
    aim: &Aim,
    by: [f32; 2],
    modifiers: Modifiers,
) -> Result<Option<Hit>, Stop> {
    let by = Point::new(by[0], by[1]).map_err(unsent)?;
    let hit = approach(hand, aim, Contact::Pass)?;
    hand.holding(modifiers, |hand| hand.scroll(hit.at, by))?;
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

fn type_key(
    hand: &mut Hand<'_>,
    key: Key,
    count: u8,
    focus: Option<u64>,
) -> Result<Option<Hit>, Stop> {
    let recipient = match focus {
        Some(id) => Some(focus_in(hand.ui, id)?),
        None => focused(hand.ui).map_err(unsent)?,
    };
    hand.holding(key.modifiers, |hand| {
        for _ in 0..count {
            hand.tap(key)?;
        }
        Ok(())
    })?;
    Ok(Some(keyed(recipient)))
}

fn type_text(hand: &mut Hand<'_>, id: u64, text: &str) -> Result<Option<Hit>, Stop> {
    let editor = focus_in(hand.ui, id)?;
    let semantics = editor.details.semantics.as_ref();
    if semantics.is_some_and(|semantics| semantics.read_only) {
        return Err(InputRefusal::ReadOnly { id }.into());
    }
    if !hand.ui.interaction_state().text_input_active {
        return Err(InputRefusal::NotAnEditor { id }.into());
    }
    hand.text(text).map_err(|error| hand.failed(error))?;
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
