//! One call and the slot its result arrives in.

use crate::{ToolError, ToolOutput};
use std::{
    fmt,
    future::Future,
    pin::Pin,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    task::{Context, Poll, Waker},
    time::Duration,
};

type Outcome = Result<ToolOutput, ToolError>;

type AtEnd = Box<dyn FnOnce(bool) + Send>;

#[derive(Default)]
struct State {
    outcome: Option<Outcome>,
    /// Set by the first outcome; a later one changes nothing.
    settled: bool,
    waker: Option<Waker>,
    /// See [`Slot::at_end`].
    at_end: Option<AtEnd>,
}

/// Where a call's outcome arrives, once.
#[derive(Default)]
pub(crate) struct Slot {
    state: Mutex<State>,
    ready: Condvar,
}

impl Slot {
    /// The state changes in single assignments, so a poisoned lock still
    /// guards a consistent one.
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether nobody waits for an outcome any more.
    pub(crate) fn is_settled(&self) -> bool {
        self.lock().settled
    }

    /// Sleeps for `time`, or until nobody waits for an outcome any more.
    /// Returns whether somebody still does.
    pub(crate) fn pause(&self, time: Duration) -> bool {
        let waiting = |state: &mut State| !state.settled;
        let paused = self.ready.wait_timeout_while(self.lock(), time, waiting);
        !paused.unwrap_or_else(PoisonError::into_inner).0.settled
    }

    /// Runs `act` unless nobody waits for an outcome any more, which does not
    /// change meanwhile.
    pub(crate) fn while_waiting(&self, act: impl FnOnce() -> bool) -> bool {
        let state = self.lock();
        !state.settled && act()
    }

    /// Has `act` told, when the tool is done, whether its answer is the outcome.
    /// If so, nobody has seen the answer yet. Otherwise the call was cancelled
    /// or closed first. A session may be locked in `act`, but not a call.
    pub(crate) fn at_end(&self, act: impl FnOnce(bool) + Send + 'static) {
        self.lock().at_end = Some(Box::new(act));
    }

    /// Settles a call that still waits with what the tool answered.
    pub(crate) fn finish(&self, outcome: Outcome) {
        self.end(outcome, true);
    }

    /// Settles a call that still waits, whose tool ended without an answer.
    pub(crate) fn abort(&self, outcome: Outcome) {
        self.end(outcome, false);
    }

    fn end(&self, outcome: Outcome, answered: bool) {
        let mut state = self.lock();
        let at_end = state.at_end.take();
        if state.settled {
            drop(state);
            if let Some(act) = at_end {
                act(false);
            }
            return;
        }
        if let Some(act) = at_end {
            act(answered);
        }
        self.settle_in(state, outcome);
    }

    /// Settles a call that still waits, and wakes whoever waits for it.
    pub(crate) fn settle(&self, outcome: Outcome) {
        self.settle_in(self.lock(), outcome);
    }

    fn settle_in(&self, mut state: MutexGuard<'_, State>, outcome: Outcome) {
        if state.settled {
            return;
        }
        state.settled = true;
        state.outcome = Some(outcome);
        let waker = state.waker.take();
        drop(state);
        self.ready.notify_all();
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

/// A call that was started with [`ToolSession::call`](crate::ToolSession::call).
///
/// It is a [`Future`] that works with any executor and blocks no thread of it.
/// Without an executor, [`Self::wait`] blocks and [`Self::try_result`] asks
/// whether the answer is there. Cancelling settles it at once. Otherwise it settles
/// soon after
/// [`ToolOptions::call_timeout`](crate::ToolOptions::call_timeout) at the latest
/// or, for `ui_wait`, that long after the time it was told to wait. An image is
/// encoded after that, which takes longer the larger it is, and an application's
/// own tool can have [`ToolWork`](crate::ToolWork) that takes any time.
/// The result is handed out once; after that the call reports
/// [`ToolError::Cancelled`].
///
/// Dropping the call cancels it.
#[must_use = "dropping a call cancels it"]
pub struct ToolCall {
    slot: Arc<Slot>,
}

impl ToolCall {
    pub(crate) const fn new(slot: Arc<Slot>) -> Self {
        Self { slot }
    }

    /// Blocks until the call settles. The UI thread answers calls, so never
    /// wait on that thread.
    ///
    /// # Errors
    /// The reason why the tool did not answer; see [`ToolError`].
    pub fn wait(self) -> Result<ToolOutput, ToolError> {
        let waiting = |state: &mut State| !state.settled;
        let state = self.slot.ready.wait_while(self.slot.lock(), waiting);
        let mut state = state.unwrap_or_else(PoisonError::into_inner);
        state.outcome.take().unwrap_or(Err(ToolError::Cancelled))
    }

    /// The outcome if the call has settled, otherwise `None`. Never blocks.
    #[must_use]
    pub fn try_result(&mut self) -> Option<Result<ToolOutput, ToolError>> {
        let mut state = self.slot.lock();
        let settled = state.settled;
        settled.then(|| state.outcome.take().unwrap_or(Err(ToolError::Cancelled)))
    }

    /// Settles a call that still waits with [`ToolError::Cancelled`]. A result
    /// that has arrived is kept. Input that has not started never will, but a
    /// step that the interface is carrying out is completed.
    pub fn cancel(&self) {
        self.slot.settle(Err(ToolError::Cancelled));
    }
}

impl Future for ToolCall {
    type Output = Result<ToolOutput, ToolError>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut state = self.slot.lock();
        if state.settled {
            let outcome = state.outcome.take();
            return Poll::Ready(outcome.unwrap_or(Err(ToolError::Cancelled)));
        }
        state.waker = Some(cx.waker().clone());
        Poll::Pending
    }
}

impl Drop for ToolCall {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl fmt::Debug for ToolCall {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ToolCall")
            .field("settled", &self.slot.lock().settled)
            .finish()
    }
}

#[cfg(test)]
mod tests;
