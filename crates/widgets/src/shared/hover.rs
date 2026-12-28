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

/// Takes over what the pointer rests on, and repaints when it is another
/// thing.
pub(crate) fn set_hovered<T: PartialEq>(cx: &mut EventContext, shown: &mut T, hovered: T) {
    if *shown != hovered {
        *shown = hovered;
        cx.invalidate(Invalidation::Paint);
    }
}
