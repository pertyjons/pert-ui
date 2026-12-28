//! Where the pointer rests over a component, and showing it.

use crate::{EventContext, Invalidation, Point, PointerEvent, PointerKind};

/// Where the pointer rests over the component, in its own coordinates, also
/// when the event is not the pointer's.
pub(crate) fn resting_point(cx: &EventContext) -> Option<Point> {
    cx.pointer_position()
        .filter(|_| cx.pointer_inside())
        .and_then(|point| cx.to_local(point))
}

/// Where `event` lets the pointer rest over the component, or nowhere.
/// `None` for an event that does not move it.
pub(crate) fn rested(cx: &EventContext, event: PointerEvent) -> Option<Option<Point>> {
    match event.kind() {
        PointerKind::Move if !event.is_outside() => Some(resting_point(cx)),
        PointerKind::Move | PointerKind::Leave => Some(None),
        _ => None,
    }
}

/// Tells the pointer's own motion from what only looks like it.
///
/// It keeps the window position of the last move, press or leave a component
/// received, whatever its state, and is never cleared: a move that the
/// runtime refreshes after a layout, or that repeats the position under a
/// component shown or enabled since, is no motion.
#[derive(Debug, Default)]
pub(crate) struct Motion(Option<Point>);
impl Motion {
    /// Notes `event`, and returns whether the pointer moved to it.
    pub(crate) fn moved(&mut self, event: PointerEvent) -> bool {
        match event.kind() {
            PointerKind::Move | PointerKind::Press(_) | PointerKind::Leave => {
                let elsewhere = self.0.replace(event.position()) != Some(event.position());
                elsewhere && event.kind() == PointerKind::Move && !event.is_refresh()
            }
            _ => false,
        }
    }
}

/// Takes over what the pointer rests on, and repaints when it is another
/// thing.
pub(crate) fn set_hovered<T: PartialEq>(cx: &mut EventContext, shown: &mut T, hovered: T) {
    if *shown != hovered {
        *shown = hovered;
        cx.invalidate(Invalidation::Paint);
    }
}
