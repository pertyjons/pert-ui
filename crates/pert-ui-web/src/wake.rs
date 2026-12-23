//! Waking a session from outside it, as `UiSender::send` does.

use crate::{frame::schedule_if_needed, session::SessionState};
use pert_ui::host::{HostIntegration, Runtime};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::{Rc, Weak},
};

/// Schedules a session's next step, unless the session is gone.
struct Wake {
    /// Whether a task is posted that has not run.
    posted: Cell<bool>,
    schedule: Box<dyn Fn()>,
}

thread_local! {
    /// The mounted sessions of this thread. The delivery callback has to be
    /// `Send`, which a session is not, so it only knows the number of its own.
    static WAKES: RefCell<(u64, HashMap<u64, Rc<Wake>>)> = RefCell::default();
}

/// Keeps a session reachable for wakes until it is dropped.
pub(crate) struct WakeRegistration(u64);

impl Drop for WakeRegistration {
    fn drop(&mut self) {
        // Dropped after the registry is free again.
        let _wake = WAKES.with_borrow_mut(|(_, wakes)| wakes.remove(&self.0));
    }
}

/// Lets wakes of `runtime` schedule the session `state`, which owns it.
///
/// A wake can arrive while the session is borrowed, from a handler or a frame,
/// so it only posts one task, which runs when the browser has left the code
/// that sent it.
pub(crate) fn deliver_wakes<S: 'static>(
    runtime: &Runtime,
    state: Weak<RefCell<SessionState<S>>>,
) -> WakeRegistration {
    let wake = Rc::new(Wake {
        posted: Cell::new(false),
        schedule: Box::new(move || {
            if let Some(state) = state.upgrade() {
                schedule_if_needed(&state);
            }
        }),
    });
    let id = WAKES.with_borrow_mut(|(last, wakes)| {
        *last += 1;
        wakes.insert(*last, wake);
        *last
    });
    runtime.set_wake_delivery(move || post(id));
    WakeRegistration(id)
}

/// Posts the task of session `id`; `false` when it is gone, or belongs to
/// another thread.
fn post(id: u64) -> bool {
    let Some(wake) = WAKES.with_borrow(|(_, wakes)| wakes.get(&id).cloned()) else {
        return false;
    };
    if !wake.posted.replace(true) {
        wasm_bindgen_futures::spawn_local(async move {
            wake.posted.set(false);
            (wake.schedule)();
        });
    }
    true
}
