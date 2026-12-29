//! Asks what a press would reach, without pressing.

use super::{Aim, Stop, lineage, locate, record, select, unsent, visit};
use crate::{InputRefusal, call::Slot};
use pert_ui::{
    ModalScope, Point, PressTarget, Runtime, RuntimeError,
    host::HostIntegration,
    inspection::{ComponentInspection, Detail, InspectionQuery, Selector},
};
use std::sync::{
    Arc,
    mpsc::{Receiver, channel},
};

/// Where to look.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Subject {
    Aim(Aim),
    Point {
        /// The main window when missing.
        window: Option<u64>,
        at: [f32; 2],
    },
}

/// What a press would do at a point.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Reached {
    /// Offers it to a component.
    Component,
    /// Goes to the component that holds the pointer.
    Captured,
    /// Belongs to the drag that is going on.
    Drag,
    /// Closes an open menu or popover.
    Dismisses,
    /// Stops at a dialog.
    Blocked(ModalScope),
    Nothing,
}

#[derive(Debug)]
pub(crate) struct Found {
    pub(crate) window: u64,
    pub(crate) at: Point,
    pub(crate) reached: Reached,
    /// What is reached, and what it is in, from the inside out.
    pub(crate) path: Vec<ComponentInspection>,
}

/// A question on its way to the UI thread. It sends nothing to the interface.
pub(crate) struct Probe(Box<Question>);

type Question = dyn FnOnce(&mut Runtime) -> Result<(), RuntimeError> + Send;

impl Probe {
    /// Asks `question` unless `call` is settled by then, since nobody waits for
    /// the answer. The answer arrives at the receiver.
    pub(crate) fn new<T: Send + 'static>(
        call: Arc<Slot>,
        question: impl FnOnce(&mut Runtime) -> Result<T, Stop> + Send + 'static,
    ) -> (Self, Receiver<Result<T, Stop>>) {
        let (reply, answer) = channel();
        let ask = move |ui: &mut Runtime| {
            if call.is_settled() {
                return Ok(());
            }
            let (outcome, failure) = visit(ui, question);
            // Without a receiver, the caller has given up.
            let _ = reply.send(outcome);
            failure
        };
        (Self(Box::new(ask)), answer)
    }

    /// The host hears of a flush that fails, as it would without the question.
    pub(crate) fn answer(self, ui: &mut Runtime) -> Result<(), RuntimeError> {
        (self.0)(ui)
    }
}

/// The components of a window. They are as the latest layout left them, which is
/// also what [`reaches`] looks at.
pub(crate) fn components(ui: &mut Runtime, window: u64) -> Result<Vec<ComponentInspection>, Stop> {
    select(ui, window)?;
    let query = InspectionQuery::components(Selector::Window(window)).detail(Detail::Semantics);
    Ok(ui.query(&query).components)
}

/// Which component a press at the middle of `area` would reach, in the selected
/// window.
pub(crate) fn reaches(ui: &Runtime, [x, y, width, height]: [f32; 4]) -> Result<Option<u64>, Stop> {
    let at = Point::new(x + width / 2.0, y + height / 2.0)?;
    match ui.press_target(&ui.current_window(), at) {
        Ok(PressTarget::Component(hit)) => ui.inspection_id(&hit).map(Some).map_err(unsent),
        Ok(_) | Err(RuntimeError::Hidden) => Ok(None),
        Err(error) => Err(unsent(error)),
    }
}

pub(crate) fn find(ui: &mut Runtime, subject: &Subject) -> Result<Found, Stop> {
    let window = match subject {
        Subject::Aim(aim) => record(ui, aim.id).ok_or(InputRefusal::Gone)?.window,
        Subject::Point { window, .. } => window.unwrap_or_else(|| ui.primary_window().id()),
    };
    select(ui, window)?;
    // The answer is about the layout that a press would meet.
    ui.flush(ui.now()).map_err(unsent)?;
    let at = match subject {
        Subject::Aim(aim) => {
            let target = record(ui, aim.id).ok_or(InputRefusal::Gone)?;
            if target.window != window {
                // It moved to another window just now.
                return Err(InputRefusal::NotInView { id: aim.id }.into());
            }
            locate(&target, &aim.place)?
        }
        Subject::Point { at: [x, y], .. } => Point::new(*x, *y)?,
    };
    let (reached, id) = match ui.press_target(&ui.current_window(), at) {
        Ok(PressTarget::Component(id)) => (Reached::Component, Some(id)),
        Ok(PressTarget::Captured(id)) => (Reached::Captured, Some(id)),
        Ok(PressTarget::Drag(id)) => (Reached::Drag, Some(id)),
        Ok(PressTarget::Dismisses(id)) => (Reached::Dismisses, Some(id)),
        Ok(PressTarget::Blocked { surface, scope }) => (Reached::Blocked(scope), Some(surface)),
        // Nothing in a hidden window can be pressed.
        Ok(PressTarget::Nothing) | Err(RuntimeError::Hidden) => (Reached::Nothing, None),
        Err(error) => return Err(unsent(error)),
    };
    let path = match id {
        Some(id) => lineage(ui, ui.inspection_id(&id).map_err(unsent)?),
        None => Vec::new(),
    };
    Ok(Found {
        window,
        at,
        reached,
        path,
    })
}
