//! Scrolling while a drag rests near an edge.

use crate::{EventContext, RuntimeError, UpdateContext, shared::manipulation::AUTOSCROLL_INTERVAL};

/// The step a resting drag scrolls by at every tick of the component's timer,
/// `S::default()` for none.
#[derive(Debug, Default)]
pub(crate) struct DragScroll<S = f32> {
    step: S,
}

impl<S: Copy + Default + PartialEq> DragScroll<S> {
    /// Follows the drag to where it scrolls by `step`. The next tick keeps its
    /// time, so a stream of moves does not postpone it.
    pub(crate) fn aim(&mut self, cx: &EventContext, step: S) -> Result<(), RuntimeError> {
        let running = self.step != S::default();
        if step == S::default() {
            self.stop(cx);
        } else if !running {
            cx.set_timer(AUTOSCROLL_INTERVAL)?;
        }
        self.step = step;
        Ok(())
    }
    /// Ends the scrolling and its timer.
    pub(crate) fn stop(&mut self, cx: &EventContext) {
        if std::mem::take(&mut self.step) != S::default() {
            cx.cancel_timer();
        }
    }
    /// Ends the scrolling in an update.
    pub(crate) fn stop_in_update(&mut self, cx: &UpdateContext) {
        if std::mem::take(&mut self.step) != S::default() {
            cx.cancel_timer();
        }
    }
    /// Ends the scrolling where there is no timer to cancel or no context to
    /// cancel it with; a tick already on its way finds nothing to do.
    pub(crate) fn reset(&mut self) {
        self.step = S::default();
    }
    /// The step to scroll by at a tick, while `dragging`. The scrolling ends
    /// there unless it is [repeated](Self::repeat).
    pub(crate) fn due(&mut self, dragging: bool) -> Option<S> {
        let step = std::mem::take(&mut self.step);
        (dragging && step != S::default()).then_some(step)
    }
    /// Scrolls by `step` at the next tick too, after one that moved the
    /// content.
    pub(crate) fn repeat(&mut self, cx: &EventContext, step: S) -> Result<(), RuntimeError> {
        cx.set_timer(AUTOSCROLL_INTERVAL)?;
        self.step = step;
        Ok(())
    }
}
