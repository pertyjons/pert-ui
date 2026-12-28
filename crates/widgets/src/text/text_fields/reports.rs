//! What the built-in editors report to their host: whether a draft differs
//! from the value its editor shows at rest, and their part in a host's edit.
//! Each report is made in the editor's own event phase.
use super::ModifiedReport;
use crate::{
    EditorAttachment, EditorOutcome, EditorStart, EditorTrigger, EventContext, Notifier,
    RuntimeError, UpdateContext,
};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
};

/// What one requested delivery is for.
#[derive(Clone, Copy)]
pub(super) enum Report {
    /// The modified state differs from the one last reported.
    Modified,
    /// A refused bound value.
    Refusal,
    /// The start a host's edit asked for.
    Start,
}

/// The reports of one editor.
#[derive(Default)]
pub(super) struct Reports {
    callback: Option<ModifiedReport>,
    reported: bool,
    modified_pending: Cell<bool>,
    /// The host's edit this editor completes.
    session: Option<EditorAttachment>,
    start_pending: Cell<bool>,
    /// What the save in progress completes, reported once at its outcome.
    completing: Option<EditorTrigger>,
    notifier: Option<Notifier>,
    /// One entry per notifier request, oldest first, so each delivery makes
    /// its own report in order.
    queue: RefCell<VecDeque<Report>>,
}

impl Reports {
    /// Reports whether the draft is modified to `callback`, once per change.
    pub(super) fn on_modified(&mut self, callback: ModifiedReport) {
        self.callback = Some(callback);
    }
    /// Takes part in a host's edit.
    pub(super) fn attach(&mut self, session: EditorAttachment) {
        self.session = Some(session);
    }
    /// Whether the editor takes part in a host's edit.
    pub(super) fn has_session(&self) -> bool {
        self.session.is_some()
    }
    /// Takes over the callback and the edit of a new description. Returns
    /// whether an update has something to pick up: a start, or a callback that
    /// has not heard of a draft already held.
    pub(super) fn adopt(&mut self, next: Self) -> bool {
        let installed = self.callback.is_none() && next.callback.is_some();
        self.callback = next.callback;
        self.session = next.session;
        installed || self.has_start()
    }
    fn has_start(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(EditorAttachment::has_start)
    }
    /// Registers the notifier once there is something to report, which
    /// `other` says of the editor's own reports, and asks for the start of a
    /// new edit.
    pub(super) fn update(&mut self, cx: &UpdateContext, other: bool) {
        if self.notifier.is_none() && (self.callback.is_some() || self.session.is_some() || other) {
            self.notifier = Some(cx.notifier());
        }
        if !self.start_pending.get() && self.has_start() && self.request(Report::Start) {
            self.start_pending.set(true);
        }
    }
    /// Requests one delivery for `report`; `false` before the first update.
    /// Callable in any phase.
    pub(super) fn request(&self, report: Report) -> bool {
        let Some(notifier) = &self.notifier else {
            return false;
        };
        self.queue.borrow_mut().push_back(report);
        notifier.request();
        true
    }
    /// The report the oldest requested delivery is for.
    pub(super) fn next(&self) -> Option<Report> {
        self.queue.borrow_mut().pop_front()
    }
    /// Requests a delivery when the modified state is not the one last
    /// reported. The state is computed only when somebody hears of it.
    pub(super) fn note_modified(&self, modified: impl FnOnce() -> bool) {
        if self.callback.is_some()
            && !self.modified_pending.get()
            && modified() != self.reported
            && self.request(Report::Modified)
        {
            self.modified_pending.set(true);
        }
    }
    /// Reports the state now, which may have changed back since the request.
    pub(super) fn deliver_modified(
        &mut self,
        cx: &mut EventContext,
        modified: bool,
    ) -> Result<(), RuntimeError> {
        self.modified_pending.set(false);
        if modified == self.reported {
            return Ok(());
        }
        self.reported = modified;
        match &mut self.callback {
            Some(report) => report(cx, modified),
            None => Ok(()),
        }
    }
    /// The start of the edit, once.
    pub(super) fn take_start(&self) -> Option<EditorStart> {
        self.start_pending.set(false);
        self.session.as_ref().and_then(EditorAttachment::take_start)
    }
    /// Makes the next outcome the completion of `trigger`; `None` when it
    /// completes nothing.
    pub(super) fn completing(&mut self, trigger: Option<EditorTrigger>) {
        self.completing = trigger;
    }
    /// Reports the outcome of the save in progress, once. Every completion
    /// goes through here: the modified report is requested first, so a host
    /// that ends the edit and removes the field in its own delivery does so
    /// after the field's report.
    pub(super) fn complete(&mut self, outcome: EditorOutcome, modified: bool) {
        if let Some(trigger) = self.completing.take()
            && let Some(session) = &self.session
        {
            self.note_modified(|| modified);
            session.report(trigger, outcome);
        }
    }
}
