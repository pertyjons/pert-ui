//! The two ends of one request: the UI thread's and the waiter's.

use crate::RuntimeError;
use std::{
    fmt,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak},
    time::Duration,
};

/// Why waiting for a reply ended without one.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum WaitError {
    /// The timeout passed. The request stays queued and can be waited for
    /// again.
    #[error("no reply within the timeout")]
    Timeout,
    /// The service or its runtime closed before answering, or the request
    /// was dropped while being answered. The request will never be answered.
    #[error("the request was cancelled")]
    Cancelled,
    /// The reply was already taken by an earlier `wait_timeout` or
    /// `try_reply`; a reply is handed out once.
    #[error("the reply was already taken")]
    Taken,
}

/// One answer from the UI thread.
#[derive(Clone, Debug, PartialEq)]
pub struct InspectionReply<T> {
    /// The requested value, captured after the flush that answered.
    pub value: T,
    /// The error that flush returned, if it failed. The value still describes
    /// the state the flush left behind, as [`Runtime::inspect`](crate::Runtime::inspect) would report
    /// it afterwards. The owned cause is safe to move to the requesting thread;
    /// application errors retain their original error object. Format it only at
    /// the application transport boundary when a text diagnostic is needed.
    pub flush_error: Option<RuntimeError>,
}

enum SlotState<T> {
    Waiting,
    Answered(InspectionReply<T>),
    Taken,
    Cancelled,
}

struct Slot<T> {
    state: Mutex<SlotState<T>>,
    ready: Condvar,
}

impl<T> Slot<T> {
    /// The state only moves forward under the lock, so a poisoned lock still
    /// guards a consistent state.
    fn lock(&self) -> MutexGuard<'_, SlotState<T>> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// Settles a slot that still waits, and wakes its waiters.
    fn fill(&self, state: SlotState<T>) {
        let mut guard = self.lock();
        if matches!(*guard, SlotState::Waiting) {
            *guard = state;
            drop(guard);
            self.ready.notify_all();
        }
    }
    /// Takes an arrived reply, leaving the slot `Taken`; reports the other
    /// terminal states, and `Waiting` as `Timeout`.
    fn take(guard: &mut SlotState<T>) -> Result<InspectionReply<T>, WaitError> {
        let (left, result) = match std::mem::replace(guard, SlotState::Taken) {
            SlotState::Waiting => (SlotState::Waiting, Err(WaitError::Timeout)),
            SlotState::Answered(reply) => (SlotState::Taken, Ok(reply)),
            SlotState::Taken => (SlotState::Taken, Err(WaitError::Taken)),
            SlotState::Cancelled => (SlotState::Cancelled, Err(WaitError::Cancelled)),
        };
        *guard = left;
        result
    }
}

/// The UI thread's end of one request. Dropping it unanswered cancels the
/// request, so a batch that is dropped while a provider unwinds, or a queue
/// that closes, releases every waiter.
pub(crate) struct ReplyHandle<T>(Arc<Slot<T>>);

impl<T> ReplyHandle<T> {
    pub(crate) fn new() -> (Self, Pending<T>) {
        let slot = Arc::new(Slot {
            state: Mutex::new(SlotState::Waiting),
            ready: Condvar::new(),
        });
        (Self(slot.clone()), Pending { slot })
    }
    /// What cancels the request while another owner keeps this handle.
    pub(super) fn canceller(&self) -> Canceller<T> {
        Canceller(Arc::downgrade(&self.0))
    }
    /// Whether a [`Canceller`] has released the waiter, so that no answer
    /// reaches it any more.
    pub(crate) fn is_cancelled(&self) -> bool {
        matches!(*self.0.lock(), SlotState::Cancelled)
    }
    /// Releases the waiter with `value`.
    pub(crate) fn answer(self, value: T, flush_error: Option<&RuntimeError>) {
        self.0.fill(SlotState::Answered(InspectionReply {
            value,
            flush_error: flush_error.cloned(),
        }));
    }
}

/// Cancels a request that has no answer; an answered one keeps its reply.
impl<T> Drop for ReplyHandle<T> {
    fn drop(&mut self) {
        self.0.fill(SlotState::Cancelled);
    }
}

/// Cancels one request from outside its handle.
pub(super) struct Canceller<T>(Weak<Slot<T>>);
impl<T> Canceller<T> {
    /// Whether the request still waits for its reply.
    pub(super) fn is_waiting(&self) -> bool {
        let slot = self.0.upgrade();
        slot.is_some_and(|slot| matches!(*slot.lock(), SlotState::Waiting))
    }
    pub(super) fn cancel(&self) {
        if let Some(slot) = self.0.upgrade() {
            slot.fill(SlotState::Cancelled);
        }
    }
}

/// A reply that has not necessarily arrived yet.
///
/// Returned by every [`InspectionClient`](crate::InspectionClient) request. A reply is handed out
/// once: after `wait_timeout` or `try_reply` returned it, later calls report
/// [`WaitError::Taken`]. Dropping the value discards the answer when it comes,
/// without affecting other requests; it does not withdraw the request from
/// the queue. `Send` and `Sync`, so a request may be made on one thread and
/// awaited on another.
#[must_use = "dropping a pending reply discards the answer"]
pub struct Pending<T> {
    slot: Arc<Slot<T>>,
}

impl<T> fmt::Debug for Pending<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let state = match &*self.slot.lock() {
            SlotState::Waiting => "waiting",
            SlotState::Answered(_) => "answered",
            SlotState::Taken => "taken",
            SlotState::Cancelled => "cancelled",
        };
        f.debug_struct("Pending").field("state", &state).finish()
    }
}

impl<T> Pending<T> {
    /// Blocks until the reply arrives or the request is cancelled.
    ///
    /// On the UI thread it blocks forever unless the reply has already
    /// arrived, since the reply comes from that thread's flush and, for a
    /// capture, from the host rendering the frame after it. There, take the
    /// reply with [`Self::try_reply`] after the flush that serves the request
    /// (and for a capture after the host has served it), which reports
    /// [`WaitError::Timeout`] instead of blocking if it has not arrived. On
    /// single-threaded `wasm32` targets this never blocks and behaves like
    /// [`Self::try_reply`].
    ///
    /// # Errors
    /// [`WaitError::Cancelled`] when the service or runtime closed first,
    /// [`WaitError::Taken`] when the reply was already taken, and on `wasm32`
    /// [`WaitError::Timeout`] when no reply is ready yet.
    pub fn wait(self) -> Result<InspectionReply<T>, WaitError> {
        self.settle(None)
    }

    /// Blocks for at most `timeout`. On [`WaitError::Timeout`] the request
    /// stays queued and this value can be waited for again; the timeout does
    /// not withdraw it. A timeout too large to represent waits without bound.
    /// On single-threaded `wasm32` targets this checks immediately without
    /// blocking.
    ///
    /// # Errors
    /// [`WaitError::Timeout`], [`WaitError::Cancelled`] or [`WaitError::Taken`].
    pub fn wait_timeout(&self, timeout: Duration) -> Result<InspectionReply<T>, WaitError> {
        self.settle(Some(timeout))
    }

    /// Takes the reply if it has arrived, without blocking.
    ///
    /// # Errors
    /// [`WaitError::Timeout`] while the request is still queued,
    /// [`WaitError::Cancelled`] once it never will be answered, and
    /// [`WaitError::Taken`] when the reply was already taken.
    pub fn try_reply(&self) -> Result<InspectionReply<T>, WaitError> {
        Slot::take(&mut self.slot.lock())
    }
    /// Takes the reply, after waiting for it at most `timeout` where threads
    /// can wait.
    #[cfg(not(target_arch = "wasm32"))]
    fn settle(&self, timeout: Option<Duration>) -> Result<InspectionReply<T>, WaitError> {
        let started = std::time::Instant::now();
        let waiting = |state: &mut SlotState<T>| matches!(state, SlotState::Waiting);
        let (guard, ready) = (self.slot.lock(), &self.slot.ready);
        let mut guard = match timeout {
            None => ready
                .wait_while(guard, waiting)
                .unwrap_or_else(PoisonError::into_inner),
            Some(timeout) => {
                // Taking the lock can have used some of it.
                let left = timeout.saturating_sub(started.elapsed());
                ready
                    .wait_timeout_while(guard, left, waiting)
                    .unwrap_or_else(PoisonError::into_inner)
                    .0
            }
        };
        Slot::take(&mut guard)
    }
    #[cfg(target_arch = "wasm32")]
    fn settle(&self, _: Option<Duration>) -> Result<InspectionReply<T>, WaitError> {
        self.try_reply()
    }
}
