//! What a session holds between its calls, and when it is let go of.

use super::hand::Grasp;
use crate::{ToolError, session::SessionShared};
use pert_ui::{
    Modifiers, Point, PointerButton, PressTarget, Runtime, SendError, UiSender,
    host::HostIntegration,
};
use std::{
    collections::BTreeMap,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak},
    time::{Duration, Instant},
};

use super::Message;

/// How the interface has taken the button that is held.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct Grip {
    claimed: bool,
    dragging: bool,
    captured: bool,
    /// The buttons that are down, each with its press. A person can press
    /// another one.
    presses: BTreeMap<PointerButton, u64>,
    /// The component that has the pointer, where that can be told.
    owner: Option<u64>,
}

impl Grip {
    /// How the selected window has taken `grasp`.
    pub(super) fn read(ui: &Runtime) -> Self {
        let state = ui.interaction_state();
        // The answer is the same for every point while the pointer is taken.
        let owner = match ui.press_target(&ui.current_window(), Point::default()) {
            Ok(PressTarget::Captured(owner) | PressTarget::Drag(owner)) => {
                ui.inspection_id(&owner).ok()
            }
            _ => None,
        };
        Self {
            claimed: state.pointer_buttons_claimed,
            dragging: state.dragging,
            captured: state.pointer_captured,
            presses: ui.button_presses(),
            owner,
        }
    }

    /// Whether nobody has ended this. A drag or a capture can also begin while
    /// nothing is sent, for example after a long press.
    fn lasts(&self, now: &Self) -> bool {
        // A drag may have another source than what was pressed.
        let begun = now.dragging && !self.dragging;
        let same_owner = self.owner == now.owner || self.owner.is_none() || now.owner.is_none();
        self.presses == now.presses
            && (begun || same_owner)
            && (now.claimed || !self.claimed)
            && (now.dragging || !self.dragging)
            && (now.captured || now.dragging || !self.captured)
    }
}

/// Buttons and keys that one session has pressed and not released.
pub(super) struct Held {
    pub(super) session: Weak<SessionShared>,
    pub(super) window: u64,
    /// The component that the answers describe.
    pub(super) target: Option<u64>,
    pub(super) grasp: Grasp,
    pub(super) grip: Grip,
    pub(super) until: Instant,
    /// Whether the latest step ended badly. Nobody else had a turn after that,
    /// so whatever is held is to be let go of.
    pub(super) failed: bool,
}

impl Held {
    pub(super) fn belongs_to(&self, session: &Arc<SessionShared>) -> bool {
        std::ptr::eq(self.session.as_ptr(), Arc::as_ptr(session))
    }

    /// Whether the time is up or the session has closed.
    pub(super) fn is_over(&self) -> bool {
        let open = self.session.upgrade();
        self.until <= Instant::now() || open.is_none_or(|session| session.is_closed())
    }

    /// Whether the call that began to hold it ended without an answer.
    pub(super) fn is_given_up(&self) -> bool {
        let session = self.session.upgrade();
        session.is_some_and(|session| session.take_given_up())
    }

    /// Whether the selected window, which is the one it is held in, has exactly
    /// this input and no other.
    pub(super) fn is_intact(&self, ui: &Runtime) -> bool {
        let keyboard = ui.keyboard();
        let keys = keyboard.pressed().count() == self.grasp.keys.len()
            && self.grasp.keys.iter().all(|key| keyboard.is_pressed(key.0));
        keys && keyboard.modifiers() == self.grasp.modifiers() && self.grip.lasts(&Grip::read(ui))
    }

    /// Whether some of it is still held. After it was lost, for example with
    /// the window's focus, a person may already hold something else.
    pub(super) fn remains(&self, ui: &Runtime) -> bool {
        let mut keys = self.grasp.keys.iter();
        let presses = ui.button_presses();
        let own = |(button, _)| {
            let press = presses.get(&button);
            press.is_some() && press == self.grip.presses.get(&button)
        };
        keys.any(|key| ui.keyboard().is_pressed(key.0)) || self.grasp.button.is_some_and(own)
    }

    pub(super) fn describe(&self) -> Holding {
        Holding {
            window: self.window,
            button: self.grasp.button.map(|(button, _)| button),
            keys: self.grasp.keys.iter().map(|key| key.0).collect(),
            time: self.until.saturating_duration_since(Instant::now()),
        }
    }
}

/// What is held after a step.
#[derive(Clone, Debug)]
pub(crate) struct Holding {
    pub(crate) window: u64,
    pub(crate) button: Option<PointerButton>,
    pub(crate) keys: Vec<pert_ui::KeyCode>,
    /// How long, unless another step comes.
    pub(crate) time: Duration,
}

/// The modifiers in `all` that are not in `known`.
pub(super) const fn without(all: Modifiers, known: Modifiers) -> Modifiers {
    Modifiers {
        control: all.control && !known.control,
        alt: all.alt && !known.alt,
        shift: all.shift && !known.shift,
        super_key: all.super_key && !known.super_key,
    }
}

#[derive(Default)]
struct Due {
    /// When to let go, while something is held.
    at: Option<Instant>,
    watched: bool,
    ended: bool,
}

/// Reminds the UI thread to let go when nobody else will. The UI thread
/// decides; a reminder at the wrong time changes nothing.
pub(crate) struct Watch {
    due: Mutex<Due>,
    changed: Condvar,
    input: UiSender<Message>,
    pub(super) timeout: Duration,
}

/// How long to wait when the interface has no room for a reminder.
const AGAIN: Duration = Duration::from_millis(250);

impl Watch {
    pub(crate) fn new(input: UiSender<Message>, timeout: Duration) -> Self {
        Self {
            due: Mutex::default(),
            changed: Condvar::new(),
            input,
            // An `Instant` cannot be arbitrarily far away.
            timeout: timeout.min(Duration::from_secs(24 * 60 * 60)),
        }
    }

    fn due(&self) -> MutexGuard<'_, Due> {
        self.due.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts the thread that reminds, once. A step that will hold something
    /// needs it first.
    pub(crate) fn start(self: &Arc<Self>) -> Result<(), ToolError> {
        let mut due = self.due();
        if !due.watched {
            let watch = self.clone();
            std::thread::Builder::new()
                .name("pert-ui-mcp-hold".into())
                .spawn(move || watch.run())
                .map_err(|error| ToolError::Thread(error.to_string()))?;
            due.watched = true;
        }
        Ok(())
    }

    fn run(&self) {
        let mut due = self.due();
        // What is held when the host ends is let go of first.
        while !due.ended || due.at.is_some() {
            let pause = match due.at {
                None => {
                    let waited = self.changed.wait(due);
                    due = waited.unwrap_or_else(PoisonError::into_inner);
                    continue;
                }
                Some(at) => at.saturating_duration_since(Instant::now()),
            };
            if pause.is_zero() {
                // One reminder is enough: whoever gets it sets the next time.
                due.at = None;
                drop(due);
                let sent = self.input.send(Message::LetGo);
                due = self.due();
                match sent {
                    Ok(()) => {}
                    Err(SendError::Full(_)) => {
                        due.at.get_or_insert_with(|| Instant::now() + AGAIN);
                    }
                    Err(SendError::Closed(_)) => return,
                }
                continue;
            }
            let waited = self.changed.wait_timeout(due, pause);
            due = waited.unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    /// Sets when to remind.
    pub(super) fn set(&self, at: Option<Instant>) {
        self.due().at = at;
        self.changed.notify_all();
    }

    /// Reminds at once if something is held, since a session has closed.
    pub(crate) fn hasten(&self) {
        let mut due = self.due();
        if due.at.is_some() {
            due.at = Some(Instant::now());
            self.changed.notify_all();
        }
    }

    /// Reminds of what is still held, and then no more.
    pub(crate) fn end(&self) {
        let mut due = self.due();
        due.ended = true;
        due.at = due.at.map(|_| Instant::now());
        drop(due);
        self.changed.notify_all();
    }
}
