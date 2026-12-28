//! Where notifications, menus and popovers go in their window.

use crate::{Rect, RuntimeError, layout::rect};

/// Places notifications of `wanted`'s size at the window's bottom right corner.
pub(in crate::runtime) fn place_notification(
    wanted: Rect,
    window: Rect,
) -> Result<Rect, RuntimeError> {
    let width = wanted.width().min(window.width());
    let height = wanted.height().min(window.height());
    rect(
        window.width() - width,
        window.height() - height,
        width,
        height,
    )
}

/// Places a menu at `wanted`, moved into the window. A submenu gives the item
/// it opens from in `flip_from` and moves to that item's left side instead of
/// over it when the right side has no room.
pub(in crate::runtime) fn place_menu(
    wanted: Rect,
    flip_from: Option<Rect>,
    window: Rect,
) -> Result<Rect, RuntimeError> {
    let [x, y, w, h] = wanted.values();
    let width = w.min(window.width());
    let height = h.min(window.height());
    let left = match flip_from {
        Some(item) if x + width > window.width() => (item.x() - width).max(0.0),
        _ => x.clamp(0.0, (window.width() - width).max(0.0)),
    };
    let top = y.clamp(0.0, (window.height() - height).max(0.0));
    rect(left, top, width, height)
}

/// Places a popover of `wanted`'s size under `anchor`, or above it when it
/// does not fit under and there is more room above, cut to the room it gets.
pub(in crate::runtime) fn place_popover(
    anchor: Rect,
    wanted: Rect,
    window: Rect,
) -> Result<Rect, RuntimeError> {
    let [x, y, _, h] = anchor.values();
    let width = wanted.width().min(window.width());
    let height = wanted.height().min(window.height());
    let left = x.clamp(0.0, (window.width() - width).max(0.0));
    let below = (window.height() - y - h).max(0.0);
    let above = y.max(0.0);
    let top = if height <= below || below >= above {
        (y + h).min(window.height())
    } else {
        (y - height).max(0.0)
    };
    let height = height.min(if top >= y + h { below } else { above });
    rect(left, top, width, height)
}
