//! A request on its way to the UI thread. It starts once and in time, or never.

use crate::{ToolError, call::Slot, session::SessionShared, tools::Deadline};
use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering},
    mpsc::{Receiver, RecvTimeoutError},
};

const QUEUED: u8 = 0;
const STARTED: u8 = 1;
const FINISHED: u8 = 2;
const GIVEN_UP: u8 = 3;

/// What became of a request that its caller no longer waits for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum GivenUp {
    /// It had not started and never will.
    Withdrawn,
    /// It is being carried out.
    Running,
    /// It was carried out just now, so its answer is there or about to be.
    Finished,
}

/// Both ends of one request: the caller's, and the UI thread's.
#[derive(Clone)]
pub(crate) struct Ticket {
    pub(crate) session: Arc<SessionShared>,
    call: Arc<Slot>,
    deadline: Deadline,
    progress: Arc<AtomicU8>,
}

impl Ticket {
    pub(crate) fn new(session: &Arc<SessionShared>, call: &Arc<Slot>, deadline: Deadline) -> Self {
        Self {
            session: session.clone(),
            call: call.clone(),
            deadline,
            progress: Arc::default(),
        }
    }

    fn advance(&self, from: u8, to: u8) -> bool {
        self.progress
            .compare_exchange(from, to, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    /// Whether the caller still waits and has time left.
    pub(crate) fn is_wanted(&self) -> bool {
        !self.call.is_settled() && !self.deadline.left().is_zero()
    }

    /// On the UI thread, before the first effect: whether to carry it out. A
    /// call that is cancelled and a session that closes do so either before
    /// this or after it.
    pub(crate) fn start(&self) -> bool {
        let in_time = || !self.deadline.left().is_zero() && self.advance(QUEUED, STARTED);
        self.call.while_waiting(|| self.session.while_open(in_time))
    }

    /// Whether the caller has stopped waiting while it was carried out.
    pub(crate) fn is_given_up(&self) -> bool {
        self.progress.load(Ordering::Acquire) == GIVEN_UP
    }

    /// Whether there was no time left for it to start.
    pub(crate) fn is_late(&self) -> bool {
        self.deadline.left().is_zero()
    }

    /// On the UI thread, when nothing but the answer is left: whether the caller
    /// has waited for it. It waits for the answer after this, however long.
    pub(crate) fn finish(&self) -> bool {
        self.advance(STARTED, FINISHED)
    }

    /// Waits for the answer to a request that is carried out in one go, for as
    /// long as the call has left.
    pub(crate) fn wait<T>(&self, answer: &Receiver<T>) -> Result<T, ToolError> {
        match answer.recv_timeout(self.deadline.left()) {
            Ok(answer) => Ok(answer),
            Err(RecvTimeoutError::Timeout) => match self.give_up() {
                GivenUp::Withdrawn => Err(ToolError::TimedOut),
                GivenUp::Running => Err(ToolError::OutcomeUnknown { completed: 0 }),
                GivenUp::Finished => answer.recv().map_err(|_| ToolError::Closed),
            },
            // It was dropped, since it came too late or since nobody takes
            // requests any more.
            Err(RecvTimeoutError::Disconnected) if self.is_late() => Err(ToolError::TimedOut),
            Err(RecvTimeoutError::Disconnected) => Err(ToolError::Closed),
        }
    }

    /// Says that the caller stops waiting.
    pub(crate) fn give_up(&self) -> GivenUp {
        if self.advance(QUEUED, GIVEN_UP) {
            GivenUp::Withdrawn
        } else if self.advance(STARTED, GIVEN_UP) {
            GivenUp::Running
        } else {
            GivenUp::Finished
        }
    }
}
