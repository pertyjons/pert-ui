//! Gestures that end where nothing can be told to the runtime.

use crate::UpdateContext;

/// Whether a gesture ended without releasing its pointer or its timer, as
/// when another description takes its target away. The update the description
/// requests releases them, before anything it reads can fail.
#[derive(Debug, Default)]
pub(crate) struct Ended(bool);

impl Ended {
    /// Notes the end of a gesture that was `active`, and returns `active`.
    pub(crate) fn note(&mut self, active: bool) -> bool {
        self.0 |= active;
        active
    }
    /// Releases what the ended gesture holds, and returns whether one did. A
    /// gesture that started since loses its pointer too.
    pub(crate) fn release(&mut self, cx: &mut UpdateContext) -> bool {
        let ended = std::mem::take(&mut self.0);
        if ended {
            cx.cancel_input();
        }
        ended
    }
    /// The runtime has released everything.
    pub(crate) fn reset(&mut self) {
        self.0 = false;
    }
}
