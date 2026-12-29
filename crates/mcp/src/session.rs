//! One client's use of the tools.

use crate::{
    ToolCall, ToolDescription, ToolError, ToolGrants, ToolHost, ToolOutput,
    application::{self, Offered},
    call::Slot,
    host::HostShared,
    tools::{self, Checked, Deadline, Observation, Tool},
};
use serde_json::Value;
use std::{
    collections::{BTreeMap, VecDeque},
    fmt,
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak, atomic::Ordering},
    task::{Context, Poll, Waker},
};

/// How many answers of each kind a session keeps.
const KEPT_OBSERVATIONS: usize = 8;

#[derive(Default)]
struct State {
    closed: bool,
    calls: Vec<Weak<Slot>>,
    /// Who waits for the end, by the number of the waiting future.
    closed_wakers: BTreeMap<u64, Waker>,
    /// How many such futures there have been.
    waiting: u64,
    /// A call that held input ended without its caller hearing of it.
    gave_up: bool,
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

/// Finds a kept answer and makes it the last to be dropped, so that a client can
/// go on comparing with the same one.
fn renew<T>(kept: &mut VecDeque<Arc<T>>, is: impl Fn(&T) -> bool) -> Option<Arc<T>> {
    let found = kept.iter().position(|kept| is(kept))?;
    let found = kept.remove(found)?;
    kept.push_back(found.clone());
    Some(found)
}

/// A tool that a session offers.
#[derive(Clone, Debug)]
pub(crate) enum SessionTool {
    Interface(Tool),
    Application(Arc<Offered>),
}

impl SessionTool {
    pub(crate) fn name(&self) -> &str {
        match self {
            Self::Interface(tool) => tool.name(),
            Self::Application(tool) => tool.name(),
        }
    }

    fn description(&self) -> ToolDescription {
        match self {
            Self::Interface(tool) => tool.description(),
            Self::Application(tool) => tool.description(),
        }
    }

    /// Runs the tool on a thread that may wait for the interface.
    fn run(
        &self,
        session: &Arc<SessionShared>,
        arguments: Value,
        deadline: Deadline,
        call: &Arc<Slot>,
    ) -> Result<ToolOutput, ToolError> {
        match self {
            Self::Interface(tool) => tool.run(session, arguments, deadline, call),
            Self::Application(tool) => application::run(tool, session, arguments, deadline, call),
        }
    }
}

/// What a session's handle and its running calls share.
pub(crate) struct SessionShared {
    pub(crate) host: Arc<HostShared>,
    pub(crate) grants: ToolGrants,
    /// The application's own tools that it may use.
    own: Vec<Arc<Offered>>,
    state: Mutex<State>,
}

impl SessionShared {
    pub(crate) fn new(host: Arc<HostShared>, grants: ToolGrants, own: Vec<Arc<Offered>>) -> Self {
        Self {
            host,
            grants,
            own,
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
        for waker in ended.closed_wakers.into_values() {
            waker.wake();
        }
    }

    /// The tools that this session may use.
    pub(crate) fn tools(&self) -> impl Iterator<Item = SessionTool> {
        let own = self.own.iter().cloned().map(SessionTool::Application);
        let interface = tools::granted(self.grants, self.host.kind);
        interface.map(SessionTool::Interface).chain(own)
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.state().closed
    }

    /// Runs `act` unless the session is closed, which it is not meanwhile.
    pub(crate) fn while_open(&self, act: impl FnOnce() -> bool) -> bool {
        let state = self.state();
        !state.closed && act()
    }

    /// Has the UI thread let go of what the session holds, since the call that
    /// began to hold it has ended without an answer.
    pub(crate) fn give_up(&self) {
        self.state().gave_up = true;
        self.host.watch.hasten();
    }

    /// Whether [`Self::give_up`] was called since the last time.
    pub(crate) fn take_given_up(&self) -> bool {
        std::mem::take(&mut self.state().gave_up)
    }

    /// The number of a new observation.
    pub(crate) fn observe(&self) -> u64 {
        let mut state = self.state();
        state.observations += 1;
        state.observations
    }

    /// Keeps an observation, in place of the oldest one, if the caller gets the
    /// answer.
    pub(crate) fn keep(self: &Arc<Self>, observation: Observation, call: &Slot) {
        self.keep_answered(call, move |state| {
            keep(&mut state.kept, Arc::new(observation));
        });
    }

    /// Keeps the findings of a check in the same way.
    pub(crate) fn keep_check(self: &Arc<Self>, checked: Checked, call: &Slot) {
        self.keep_answered(call, move |state| {
            keep(&mut state.checks, Arc::new(checked));
        });
    }

    fn keep_answered(
        self: &Arc<Self>,
        call: &Slot,
        keep: impl FnOnce(&mut State) + Send + 'static,
    ) {
        let session = self.clone();
        call.at_end(move |answered| {
            let mut state = session.state();
            if answered && !state.closed {
                keep(&mut state);
            }
        });
    }

    pub(crate) fn kept_check(&self, id: u64) -> Option<Arc<Checked>> {
        renew(&mut self.state().checks, |kept| kept.id == id)
    }

    pub(crate) fn kept(&self, id: u64) -> Option<Arc<Observation>> {
        renew(&mut self.state().kept, |kept| kept.id == id)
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
        let outcome = if std::thread::panicking() {
            ToolError::OutcomeUnknown { completed: None }
        } else {
            ToolError::Cancelled
        };
        self.0.abort(Err(outcome));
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
        self.shared.tools().map(|tool| tool.description()).collect()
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
    /// interface has answered it or its time is up, or until its
    /// [`ToolWork`](crate::ToolWork) ends, however long that takes.
    pub fn call(&self, name: &str, arguments: Value) -> ToolCall {
        let slot = Arc::new(Slot::default());
        if let Err(error) = self.start(name, arguments, &slot) {
            slot.settle(Err(error));
        }
        ToolCall::new(slot)
    }

    fn start(&self, name: &str, arguments: Value, slot: &Arc<Slot>) -> Result<(), ToolError> {
        let tool = self.shared.tools().find(|tool| tool.name() == name);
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
        let slot = slot.clone();
        std::thread::Builder::new()
            .name("pert-ui-mcp-call".into())
            .spawn(move || {
                // Made here, so that a thread that does not start says so.
                let unanswered = Unanswered(slot);
                // Goes first in any case, so that whoever hears of the outcome
                // can start another call at once.
                let active = active;
                if unanswered.0.is_settled() {
                    return;
                }
                let outcome: Result<ToolOutput, ToolError> =
                    tool.run(&session, arguments, deadline, &unanswered.0);
                drop(active);
                unanswered.0.finish(outcome);
            })
            .map_err(|error| ToolError::Thread(error.to_string()))?;
        Ok(())
    }

    /// Closes the session now, as dropping it would.
    pub fn close(&self) {
        self.shared.close();
    }

    /// Whether the session has closed, so that no call can succeed any more. A
    /// transport that keeps sessions between requests looks here before it uses
    /// one; [`Self::closed`] waits for it.
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.shared.is_closed()
    }

    /// Completes when the session has closed, for example because the
    /// application ended. A transport then ends its connection. The future is
    /// independent of the session's lifetime and works with any executor.
    pub fn closed(&self) -> impl Future<Output = ()> + Send + use<> {
        Closed {
            shared: self.shared.clone(),
            number: None,
        }
    }
}

/// Waits for the end of a session.
struct Closed {
    shared: Arc<SessionShared>,
    /// Where its waker is, once it waits.
    number: Option<u64>,
}

impl Future for Closed {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let shared = self.shared.clone();
        let mut state = shared.state();
        if state.closed {
            return Poll::Ready(());
        }
        let number = *self.number.get_or_insert_with(|| {
            state.waiting += 1;
            state.waiting
        });
        let earlier = state.closed_wakers.insert(number, cx.waker().clone());
        drop(state);
        // Outside the lock, as below.
        drop(earlier);
        Poll::Pending
    }
}

impl Drop for Closed {
    fn drop(&mut self) {
        if let Some(number) = self.number {
            let waker = self.shared.state().closed_wakers.remove(&number);
            // A waker can run code of its own when it goes, so not in the lock.
            drop(waker);
        }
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

#[cfg(test)]
mod tests;
