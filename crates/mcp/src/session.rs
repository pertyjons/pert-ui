//! One client's use of the tools.

use crate::{
    ToolCall, ToolDescription, ToolError, ToolGrants, ToolHost, ToolOutput,
    call::Slot,
    host::HostShared,
    tools::{self, Checked, Deadline, Observation, Tool},
};
use serde_json::Value;
use std::{
    collections::VecDeque,
    fmt,
    future::Future,
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak, atomic::Ordering},
    task::{Poll, Waker},
};

/// How many answers of each kind a session keeps.
const KEPT_OBSERVATIONS: usize = 8;

#[derive(Default)]
struct State {
    closed: bool,
    calls: Vec<Weak<Slot>>,
    closed_wakers: Vec<Waker>,
    /// The number of the latest observation; the first is 1.
    observations: u64,
    kept: VecDeque<Arc<Observation>>,
    checks: VecDeque<Arc<Checked>>,
}

fn keep<T>(kept: &mut VecDeque<T>, new: T) {
    if kept.len() == KEPT_OBSERVATIONS {
        kept.pop_front();
    }
    kept.push_back(new);
}

/// What a session's handle and its running calls share.
pub(crate) struct SessionShared {
    pub(crate) host: Arc<HostShared>,
    pub(crate) grants: ToolGrants,
    state: Mutex<State>,
}

impl SessionShared {
    pub(crate) fn new(host: Arc<HostShared>, grants: ToolGrants) -> Self {
        Self {
            host,
            grants,
            state: Mutex::default(),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Refuses later calls and releases everyone who waits.
    pub(crate) fn close(&self) {
        let ended = {
            let mut state = self.state();
            let observations = state.observations;
            std::mem::replace(
                &mut *state,
                State {
                    closed: true,
                    observations,
                    ..State::default()
                },
            )
        };
        for call in ended.calls.iter().filter_map(Weak::upgrade) {
            call.settle(Err(ToolError::Closed));
        }
        // After `closed` is set, which is what the UI thread looks at.
        self.host.watch.hasten();
        self.host.control.release(self);
        for waker in ended.closed_wakers {
            waker.wake();
        }
    }

    /// The tools that this session may use.
    pub(crate) fn granted(&self) -> impl Iterator<Item = Tool> + use<> {
        tools::granted(self.grants, self.host.kind)
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.state().closed
    }

    /// The number of a new observation.
    pub(crate) fn observe(&self) -> u64 {
        let mut state = self.state();
        state.observations += 1;
        state.observations
    }

    /// Keeps an observation, in place of the oldest one.
    pub(crate) fn keep(&self, observation: Arc<Observation>) {
        let mut state = self.state();
        if !state.closed {
            keep(&mut state.kept, observation);
        }
    }

    /// Keeps the findings of a check, in place of the oldest ones.
    pub(crate) fn keep_check(&self, checked: Arc<Checked>) {
        let mut state = self.state();
        if !state.closed {
            keep(&mut state.checks, checked);
        }
    }

    pub(crate) fn kept_check(&self, id: u64) -> Option<Arc<Checked>> {
        let state = self.state();
        state.checks.iter().find(|kept| kept.id == id).cloned()
    }

    pub(crate) fn kept(&self, id: u64) -> Option<Arc<Observation>> {
        self.state().kept.iter().find(|kept| kept.id == id).cloned()
    }
}

/// Counts a call as active until its thread is done with it.
struct Active(Arc<HostShared>);

impl Active {
    fn begin(host: &Arc<HostShared>) -> Result<Self, ToolError> {
        let room = |active: usize| (active < ToolHost::MAX_CALLS).then_some(active + 1);
        match host
            .active
            .try_update(Ordering::AcqRel, Ordering::Acquire, room)
        {
            Ok(_) => Ok(Self(host.clone())),
            Err(_) => Err(ToolError::Busy),
        }
    }
}

impl Drop for Active {
    fn drop(&mut self) {
        self.0.active.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Settles a call whose thread ends without an answer, as when it panics.
struct Unanswered(Arc<Slot>);

impl Drop for Unanswered {
    fn drop(&mut self) {
        self.0.settle(Err(ToolError::Cancelled));
    }
}

/// One client's use of the tools, from any thread.
///
/// Opened with [`ToolClient::open_session`](crate::ToolClient::open_session).
/// Several sessions can be open at once; each numbers its own observations and
/// keeps its own pages. Dropping the session closes it: its calls settle with
/// [`ToolError::Closed`].
#[must_use = "dropping a session closes it"]
pub struct ToolSession {
    shared: Arc<SessionShared>,
}

impl ToolSession {
    pub(crate) const fn new(shared: Arc<SessionShared>) -> Self {
        Self { shared }
    }

    /// The tools this session may use. They stay the same while it is open.
    #[must_use]
    pub fn tools(&self) -> Vec<ToolDescription> {
        self.shared
            .granted()
            .map(|tool| tool.description())
            .collect()
    }

    /// What this session may do.
    pub fn grants(&self) -> ToolGrants {
        self.shared.grants
    }

    /// Starts the tool `name` with a JSON object of arguments; `null` stands
    /// for no arguments. Returns at once, also when the call is refused: the
    /// [`ToolCall`] then holds the reason.
    ///
    /// Each call runs on a thread of its own, which ends with the call. At most
    /// [`ToolHost::MAX_CALLS`] run at once. A cancelled call counts until the
    /// interface has answered it or its time is up.
    pub fn call(&self, name: &str, arguments: Value) -> ToolCall {
        let slot = Arc::new(Slot::default());
        if let Err(error) = self.start(name, arguments, &slot) {
            slot.settle(Err(error));
        }
        ToolCall::new(slot)
    }

    fn start(&self, name: &str, arguments: Value, slot: &Arc<Slot>) -> Result<(), ToolError> {
        let tool = self.shared.granted().find(|tool| tool.name() == name);
        {
            let mut state = self.shared.state();
            if state.closed {
                return Err(ToolError::Closed);
            }
            state.calls.retain(|call| call.strong_count() > 0);
            state.calls.push(Arc::downgrade(slot));
        }
        let tool = tool.ok_or(ToolError::UnknownTool)?;
        let active = Active::begin(&self.shared.host)?;
        let deadline = Deadline::after(self.shared.host.timeout);
        let session = self.shared.clone();
        let unanswered = Unanswered(slot.clone());
        std::thread::Builder::new()
            .name("pert-ui-mcp-call".into())
            .spawn(move || {
                let outcome: Result<ToolOutput, ToolError> =
                    tool.run(&session, arguments, deadline, &unanswered.0);
                // Before the caller hears of the outcome, so that it can start
                // another call at once.
                drop(active);
                unanswered.0.settle(outcome);
            })
            .map_err(|error| ToolError::Thread(error.to_string()))?;
        Ok(())
    }

    /// Closes the session now, as dropping it would.
    pub fn close(&self) {
        self.shared.close();
    }

    /// Completes when the session has closed, for example because the
    /// application ended. A transport then ends its connection. The future is
    /// independent of the session's lifetime and works with any executor.
    pub fn closed(&self) -> impl Future<Output = ()> + Send + use<> {
        let shared = self.shared.clone();
        std::future::poll_fn(move |cx| {
            let mut state = shared.state();
            if state.closed {
                return Poll::Ready(());
            }
            if !state
                .closed_wakers
                .iter()
                .any(|waker| waker.will_wake(cx.waker()))
            {
                state.closed_wakers.push(cx.waker().clone());
            }
            Poll::Pending
        })
    }
}

impl Drop for ToolSession {
    fn drop(&mut self) {
        self.shared.close();
    }
}

impl fmt::Debug for ToolSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ToolSession")
            .field("grants", &self.shared.grants)
            .field("closed", &self.shared.state().closed)
            .finish_non_exhaustive()
    }
}
