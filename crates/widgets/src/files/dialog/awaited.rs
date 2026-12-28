//! What follows once the browser has the answer to one of the dialog's own
//! requests.
use crate::RequestTicket;
use std::cell::RefCell;
use std::path::{Path, PathBuf};

/// A step the dialog takes when the listing it asked for arrives: at most
/// one, with the ticket of its request. Another request for the same folder,
/// such as one the user's own navigation makes, is not the one waited for.
#[derive(Debug)]
pub(super) struct Awaited<T>(RefCell<Option<(RequestTicket<PathBuf>, T)>>);

impl<T> Default for Awaited<T> {
    fn default() -> Self {
        Self(RefCell::new(None))
    }
}
impl<T> Awaited<T> {
    /// Keeps `then` for the answer to `ticket`'s request. The host may answer
    /// while it is handed the request, so this comes before that.
    pub(super) fn wait(&self, ticket: RequestTicket<PathBuf>, then: T) {
        self.0.replace(Some((ticket, then)));
    }
    /// What follows the answer to `answer`'s request, if that is the one
    /// waited for.
    pub(super) fn answered(&self, answer: &RequestTicket<PathBuf>) -> Option<T> {
        let mut waiting = self.0.borrow_mut();
        let waiting = waiting.take_if(|(ticket, _)| ticket == answer);
        waiting.map(|(_, then)| then)
    }
    /// Stops waiting, unless for `folder`.
    pub(super) fn keep_only(&self, folder: &Path) {
        let mut waiting = self.0.borrow_mut();
        waiting.take_if(|(ticket, _)| ticket.key() != folder);
    }
    pub(super) fn forget(&self) {
        self.0.replace(None);
    }
}
