//! What a session holds between its calls, and when it is let go of.

use super::hand::Grasp;
use crate::{ToolError, session::SessionShared};
use pert_ui::{
    Modifiers, Point, PointerButton, PressTarget, Runtime, SendError, UiSender,
    host::HostIntegration,
};
use std::{
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak},
    time::{Duration, Instant},
};

use super::Message;

/// How the interface has taken what is held. Another state means that somebody
/// else has ended it or joined in.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct Grip {
    claimed: bool,
    dragging: bool,
    /// The component that has the pointer.
    by: Option<u64>,
}

impl Grip {
    /// The state of the selected window.
    pub(super) fn read(ui: &Runtime) -> Self {
        let state = ui.interaction_state();
        // A hidden window has no such component.
        let by = match ui.press_target(&ui.current_window(), Point::default()) {
            Ok(PressTarget::Captured(id) | PressTarget::Drag(id)) => ui.inspection_id(&id).ok(),
            _ => None,
        };
        Self {
            claimed: state.pointer_buttons_claimed,
            dragging: state.dragging,
            by,
        }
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

    /// Whether the selected window, which is the one it is held in, has exactly
    /// this input and no other.
    pub(super) fn is_intact(&self, ui: &Runtime) -> bool {
        let keyboard = ui.keyboard();
        let keys = keyboard.pressed().count() == self.grasp.keys.len()
            && self.grasp.keys.iter().all(|key| keyboard.is_pressed(key.0));
        keys && keyboard.modifiers() == self.grasp.modifiers() && self.grip == Grip::read(ui)
    }

    /// Whether some of it is still held. After it was lost, for example with
    /// the window's focus, a person may already hold something else.
    pub(super) fn remains(&self, ui: &Runtime) -> bool {
        let mut keys = self.grasp.keys.iter();
        keys.any(|key| ui.keyboard().is_pressed(key.0))
            || self.grasp.button.is_some() && self.grip == Grip::read(ui)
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

/// The pause between two reminders, while the interface takes none.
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
        while !due.ended {
            let pause = match due.at {
                None => {
                    let waited = self.changed.wait(due);
                    due = waited.unwrap_or_else(PoisonError::into_inner);
                    continue;
                }
                Some(at) => at.saturating_duration_since(Instant::now()),
            };
            let pause = if pause.is_zero() {
                drop(due);
                // A full queue is tried again.
                if let Err(SendError::Closed(_)) = self.input.send(Message::LetGo) {
                    return;
                }
                due = self.due();
                AGAIN
            } else {
                pause
            };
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

    pub(crate) fn end(&self) {
        self.due().ended = true;
        self.changed.notify_all();
    }
}
