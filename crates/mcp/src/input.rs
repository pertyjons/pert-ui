//! Carries out input on the UI thread, one step at a time.
//!
//! A step looks at the interface as it is now, checks that the input would
//! reach its target, and only then sends anything. Between two steps nothing is
//! held, except what a session holds on purpose with `press` and `key_down`. The
//! [`Operator`] owns that and lets go of it after an error, when its time is up
//! or when the session closes.

mod aim;
mod hand;
mod hold;
mod keys;
mod operator;
mod probe;
mod typing;

use crate::{InputRefusal, ticket::Ticket};
use aim::{Hit, locate};
pub(crate) use hold::{Holding, Watch};
pub(crate) use keys::{HeldKey, Key, held_keys, modifiers};
use operator::Operator;
use pert_ui::{
    Capacity, GeometryError, Mailbox, Modifiers, NativeWindowId, Point, PointerButton, Runtime,
    RuntimeError, UiSender,
    host::HostIntegration,
    inspection::{ComponentInspection, Detail, InspectionQuery, Selector, SemanticAction},
};
pub(crate) use probe::{Found, Probe, Reached, Subject, components, find as probe, reaches};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::mpsc::Sender,
    time::Duration,
};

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

/// What a step was sent to.
#[derive(Default)]
struct Sent {
    recipient: Option<ComponentInspection>,
    /// Where the pointer was first, for a step that uses it.
    at: Option<Point>,
}

impl Sent {
    /// Keys or text, which have no place.
    const fn to(recipient: Option<ComponentInspection>) -> Self {
        Self {
            recipient,
            at: None,
        }
    }

    /// Input to whatever has the pointer.
    const fn at(at: Point) -> Self {
        Self {
            recipient: None,
            at: Some(at),
        }
    }
}

impl From<Hit> for Sent {
    fn from(hit: Hit) -> Self {
        Self {
            recipient: Some(hit.recipient),
            at: Some(hit.at),
        }
    }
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
