//! Asks what a press would reach, without pressing.

use super::{Aim, Stop, lineage, locate, record, select, unsent, visit};
use crate::{InputRefusal, call::Slot};
use pert_ui::{
    ModalScope, Point, PressTarget, Runtime, RuntimeError, host::HostIntegration,
    inspection::ComponentInspection,
};
use std::sync::{Arc, mpsc::Sender};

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

/// A question on its way to the UI thread.
pub(crate) struct Probe {
    pub(crate) subject: Subject,
    /// Settled when nobody waits for the answer.
    pub(crate) call: Arc<Slot>,
    pub(crate) reply: Sender<Result<Found, Stop>>,
}

impl Probe {
    /// The host hears of a flush that fails, as it would without the question.
    pub(crate) fn answer(self, ui: &mut Runtime) -> Result<(), RuntimeError> {
        if self.call.is_settled() {
            return Ok(());
        }
        let (outcome, failure) = visit(ui, |ui| find(ui, &self.subject));
        // Without a receiver, the caller has given up.
        let _ = self.reply.send(outcome);
        failure
    }
}

fn find(ui: &mut Runtime, subject: &Subject) -> Result<Found, Stop> {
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
