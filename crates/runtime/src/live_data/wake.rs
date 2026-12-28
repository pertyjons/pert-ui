//! How a producer on another thread has the runtime drain its sources.

use std::sync::{
    Arc, Mutex, MutexGuard, PoisonError,
    atomic::{
        AtomicBool,
        Ordering::{Acquire, Release},
    },
};

use pert_ui_core::WakeFlag;

/// Why a wake could not be delivered.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum WakeError {
    /// The event loop, or the runtime, is gone; no wake will ever be delivered.
    #[error("the live-data wake target has closed")]
    Closed,
}

#[derive(Default)]
struct WakeShared {
    flag: WakeFlag,
    deliver: Mutex<Option<Deliver>>,
    /// Delivery failed; installing new delivery reopens the waker.
    closed: AtomicBool,
    /// The runtime shut down; nothing reopens the waker, because no flush
    /// will ever drain what a wake would announce.
    shut_down: AtomicBool,
}

impl WakeShared {
    fn is_closed(&self) -> bool {
        self.shut_down.load(Acquire) || self.closed.load(Acquire)
    }
    /// The installed delivery. A host callback that panicked while the lock was
    /// held poisons it without breaking the callback it guards, so the lock is
    /// recovered: ignoring the poison instead would make every later wake
    /// report success without being delivered.
    fn lock(&self) -> MutexGuard<'_, Option<Deliver>> {
        self.deliver.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A `Send` handle a non-real-time producer uses to have its source drained.
///
/// Created by [`Runtime::live_waker`](crate::Runtime::live_waker). Calling
/// [`Self::notify`] after publishing sets the runtime's pending flag and, when
/// a host installed delivery with
/// [`Runtime::set_wake_delivery`](crate::host::HostIntegration::set_wake_delivery), wakes
/// the event loop; concurrent notifications coalesce into one wake. The flag
/// protocol is [`WakeFlag`], and it is what makes a publish either drained by
/// the wake it raced or followed by a fresh one. A host without delivery, such
/// as a headless test, sees the pending wake in `Runtime::next_deadline`.
///
/// A notified source is drained by nothing else, so the host also notifies
/// after it restarts or drops such an endpoint; otherwise the restart or the
/// disconnection is never observed. Never call this from a real-time producer:
/// delivery reaches the operating system. Cloning shares the same flag.
#[derive(Clone)]
pub struct LiveWaker {
    shared: Arc<WakeShared>,
}

impl LiveWaker {
    /// Requests a drain of every notified source, after the publish it is for.
    ///
    /// # Errors
    /// Returns [`WakeError::Closed`] after the runtime shut down, which is
    /// permanent, or when delivery failed because the event loop has exited;
    /// the pending flag is then cleared so a later wake is not suppressed, and
    /// only newly installed delivery reopens the waker.
    pub fn notify(&self) -> Result<(), WakeError> {
        if self.shared.is_closed() {
            return Err(WakeError::Closed);
        }
        if !self.shared.flag.request() {
            return Ok(());
        }
        let deliver = self.shared.lock();
        // Rechecked under the lock `Wake::close` takes, so a shutdown that
        // raced the check above is reported instead of a pending wake no
        // flush will ever take.
        if !self.shared.shut_down.load(Acquire) && deliver.as_ref().is_none_or(|deliver| deliver())
        {
            return Ok(());
        }
        // Closed while the lock is still held, so delivery that
        // `Wake::set_delivery` installs afterwards reopens the waker instead
        // of being overwritten by this failure.
        self.shared.flag.reset();
        self.shared.closed.store(true, Release);
        Err(WakeError::Closed)
    }
}

impl core::fmt::Debug for LiveWaker {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("LiveWaker")
            .field("pending", &self.shared.flag.is_pending())
            .finish_non_exhaustive()
    }
}

/// The runtime's side of the wake protocol.
#[derive(Default)]
pub(crate) struct Wake {
    shared: Arc<WakeShared>,
}

impl Wake {
    pub(crate) fn waker(&self) -> LiveWaker {
        LiveWaker {
            shared: Arc::clone(&self.shared),
        }
    }
    /// Installs delivery and reopens a waker whose delivery failed; ignored
    /// after shutdown, which no delivery can undo.
    pub(crate) fn set_delivery(&self, deliver: Deliver) {
        let mut slot = self.shared.lock();
        // Checked under the lock `close` also takes, so a shutdown cannot
        // interleave between the check and the install.
        if !self.shared.shut_down.load(Acquire) {
            *slot = Some(deliver);
            self.shared.closed.store(false, Release);
        }
    }
    pub(crate) fn is_pending(&self) -> bool {
        self.shared.flag.is_pending()
    }
    pub(crate) fn reset(&self) -> bool {
        self.shared.flag.reset()
    }
    pub(crate) fn close(&self) {
        self.shared.shut_down.store(true, Release);
        let _ = self.shared.flag.reset();
        *self.shared.lock() = None;
    }
}

/// A host's way to wake its event loop, answering whether that loop still runs.
pub(crate) type Deliver = Box<dyn Fn() -> bool + Send + Sync>;
