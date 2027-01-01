//! Finds the point a pointer step means, and takes the pointer there.

use super::{
    Aim, Destination, Place, Stop, disabled, hand::Hand, lineage, operable, record, unsent,
};
use crate::InputRefusal;
use pert_ui::{
    Modifiers, Point, PressTarget, Runtime, RuntimeError, WidgetId,
    host::HostIntegration,
    inspection::{ComponentInspection, SemanticItem},
};

/// How many moves a drag makes on its way.
const DRAG_MOVES: u8 = 8;

/// Where a pointer step goes and what takes it there.
pub(super) struct Hit {
    pub(super) at: Point,
    pub(super) recipient: ComponentInspection,
}

/// The row a step names, if it is there and both its place and name fit. What
/// conceals its content does not tell which rows it has.
fn item<'a>(
    record: &'a ComponentInspection,
    index: Option<usize>,
    name: Option<&str>,
) -> Option<&'a SemanticItem> {
    let semantics = record.details.semantics.as_ref()?;
    if semantics.protected {
        return None;
    }
    let items = &semantics.items;
    let named = |item: &&SemanticItem| name.is_none() || item.name.as_deref() == name;
    match index {
        Some(index) => items.get(index).filter(named),
        None => {
            let mut found = items.iter().filter(named);
            // A name that several rows share points out none.
            found.next().filter(|_| found.next().is_none())
        }
    }
}

/// The point `aim` means, if it is in view.
pub(super) fn locate(record: &ComponentInspection, place: &Place) -> Result<Point, Stop> {
    let id = record.id;
    let hidden = InputRefusal::NotInView { id };
    let bounds = record.details.box_model.border_box;
    let (Some(bounds), true) = (bounds, record.visible) else {
        return Err(hidden.into());
    };
    let [left, top, width, height] = record.details.validation.clip.unwrap_or(bounds);
    let (right, bottom) = (left + width, top + height);
    if width <= 0.0 || height <= 0.0 {
        return Err(hidden.into());
    }
    let (x, y) = match place {
        Place::Middle => (left + width / 2.0, top + height / 2.0),
        Place::At([across, down]) => {
            let [x, y, width, height] = bounds;
            (x + width * across, y + height * down)
        }
        Place::Item { index, name } => {
            let item = item(record, *index, name.as_deref());
            let item = item.ok_or(InputRefusal::NoSuchItem { id })?;
            let [x, y, width, height] = item.bounds.ok_or(hidden.clone())?;
            // The middle of what is in view of the row.
            let across = x.max(left) + (x + width).min(right);
            let down = y.max(top) + (y + height).min(bottom);
            let point = (across / 2.0, down / 2.0);
            let inside = (x..=x + width).contains(&point.0) && (y..=y + height).contains(&point.1);
            if !inside {
                return Err(hidden.into());
            }
            point
        }
    };
    if !(left..=right).contains(&x) || !(top..=bottom).contains(&y) {
        return Err(hidden.into());
    }
    // The far edges belong to the next component.
    let inward = |value: f32, low: f32, high: f32| value.min(high - 0.01).max(low);
    Point::new(inward(x, left, right), inward(y, top, bottom)).map_err(unsent)
}

/// What the pointer does at a point.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Contact {
    /// Presses, which the innermost control takes.
    Press,
    /// Hovers, scrolls or drops, which controls inside the target let through.
    Pass,
}

/// Finds the point `aim` means and checks what the pointer would reach there.
pub(super) fn find(ui: &Runtime, aim: &Aim, contact: Contact) -> Result<Hit, Stop> {
    let target = record(ui, aim.id).ok_or(InputRefusal::Gone)?;
    find_in(ui, target, &aim.place, contact)
}

/// The same when `target` has just been read.
fn find_in(
    ui: &Runtime,
    target: ComponentInspection,
    place: &Place,
    contact: Contact,
) -> Result<Hit, Stop> {
    let at = locate(&target, place)?;
    reached_in(ui, target, place, at, contact)
}

/// Checks that the pointer would reach the target of `aim` at `at`.
pub(super) fn reached(ui: &Runtime, aim: &Aim, at: Point, contact: Contact) -> Result<Hit, Stop> {
    let target = record(ui, aim.id).ok_or(InputRefusal::Gone)?;
    reached_in(ui, target, &aim.place, at, contact)
}

/// The same when `target` has just been read.
fn reached_in(
    ui: &Runtime,
    target: ComponentInspection,
    place: &Place,
    at: Point,
    contact: Contact,
) -> Result<Hit, Stop> {
    let id = target.id;
    if let Place::Item { index, name } = place {
        // Another row can have come in its place since it was found.
        let item = item(&target, *index, name.as_deref());
        let item = item.ok_or(InputRefusal::NoSuchItem { id })?;
        let is_there = item.bounds.is_some_and(|[x, y, width, height]| {
            (x..=x + width).contains(&at.x()) && (y..=y + height).contains(&at.y())
        });
        if !is_there {
            return Err(InputRefusal::NotInView { id }.into());
        }
        if contact == Contact::Press && item.disabled {
            return Err(InputRefusal::Disabled { id }.into());
        }
    }
    let window = ui.current_window();
    let reached = match ui.press_target(&window, at) {
        Ok(reached) => reached,
        Err(RuntimeError::Hidden) => return Err(InputRefusal::NotInView { id }.into()),
        Err(error) => return Err(unsent(error)),
    };
    let number = |id: &WidgetId| ui.inspection_id(id).map_err(unsent);
    let hit = match &reached {
        PressTarget::Component(hit) => number(hit)?,
        PressTarget::Captured(_) | PressTarget::Drag(_) => {
            return Err(InputRefusal::InputHeld.into());
        }
        PressTarget::Dismisses(surface) => {
            let by = number(surface)?;
            return Err(InputRefusal::WouldDismiss { by }.into());
        }
        PressTarget::Blocked { surface, .. } => {
            let by = number(surface)?;
            return Err(InputRefusal::Blocked { by }.into());
        }
        PressTarget::Nothing => return Err(InputRefusal::NotInView { id }.into()),
    };
    let mut path = lineage(ui, hit);
    let Some(depth) = path.iter().position(|record| record.id == id) else {
        return Err(InputRefusal::Covered { by: hit }.into());
    };
    path.truncate(depth);
    if contact == Contact::Press
        && let Some(part) = path.iter().chain([&target]).find(|record| disabled(record))
    {
        return Err(InputRefusal::Disabled { id: part.id }.into());
    }
    // The middle of a control with a control inside is a guess, and may be the
    // wrong one of the two. An exact place is the caller's choice.
    if contact == Contact::Press
        && *place == Place::Middle
        && operable(&target)
        && let Some(inner) = path.iter().find(|record| operable(record))
    {
        return Err(InputRefusal::Covered { by: inner.id }.into());
    }
    let recipient = path.into_iter().next().unwrap_or(target);
    Ok(Hit { at, recipient })
}

/// Moves the pointer to a target, and looks again, since what the pointer
/// passes may change under it.
pub(super) fn approach(hand: &mut Hand<'_>, aim: &Aim, contact: Contact) -> Result<Hit, Stop> {
    let first = find(hand.ui, aim, contact)?;
    hand.move_to(first.at).map_err(|error| hand.failed(error))?;
    let hit = find(hand.ui, aim, contact).map_err(|stop| hand.stopped(stop))?;
    if hit.at != first.at {
        hand.move_to(hit.at).map_err(|error| hand.failed(error))?;
        return reached(hand.ui, aim, hit.at, contact);
    }
    Ok(hit)
}

/// Moves the pointer in small steps, as a hand does.
pub(super) fn glide(hand: &mut Hand<'_>, from: Point, to: Point) -> Result<(), RuntimeError> {
    for step in 1..=DRAG_MOVES {
        let part = f32::from(step) / f32::from(DRAG_MOVES);
        let between = |from: f32, to: f32| from + (to - from) * part;
        let point = Point::new(between(from.x(), to.x()), between(from.y(), to.y()))?;
        hand.move_to(if step == DRAG_MOVES { to } else { point })?;
    }
    Ok(())
}

/// Where the pointer goes from `from` while a button is down. What is held has
/// the pointer, so what covers the place does not matter.
pub(super) fn onward(ui: &Runtime, from: Point, to: &Destination) -> Result<Point, Stop> {
    let end = match to {
        Destination::By([x, y]) => Point::new(from.x() + x, from.y() + y).map_err(unsent)?,
        Destination::Place(to) => locate(&in_window(ui, to.id)?, &to.place)?,
    };
    within_window(ui, end)
}

/// A component to go to, which must be in the selected window.
fn in_window(ui: &Runtime, id: u64) -> Result<ComponentInspection, Stop> {
    let target = record(ui, id).ok_or(InputRefusal::Gone)?;
    if target.window != ui.current_window().id() {
        return Err(InputRefusal::OutsideWindow.into());
    }
    Ok(target)
}

fn within_window(ui: &Runtime, end: Point) -> Result<Point, Stop> {
    let window = ui.viewport();
    let inside =
        (0.0..window.width()).contains(&end.x()) && (0.0..window.height()).contains(&end.y());
    if !inside {
        return Err(InputRefusal::OutsideWindow.into());
    }
    Ok(end)
}

/// Where a drag that starts at `from` ends.
pub(super) fn destination(
    ui: &Runtime,
    aim: &Aim,
    from: Point,
    to: &Destination,
) -> Result<Point, Stop> {
    let end = match to {
        Destination::By([x, y]) => Point::new(from.x() + x, from.y() + y).map_err(unsent)?,
        // A control follows the pointer over itself.
        Destination::Place(to) if to.id == aim.id => {
            let target = record(ui, to.id).ok_or(InputRefusal::Gone)?;
            locate(&target, &to.place)?
        }
        Destination::Place(to) => find_in(ui, in_window(ui, to.id)?, &to.place, Contact::Pass)?.at,
    };
    within_window(ui, end)
}

pub(super) fn scroll(
    hand: &mut Hand<'_>,
    aim: &Aim,
    by: [f32; 2],
    modifiers: Modifiers,
) -> Result<Hit, Stop> {
    let by = Point::new(by[0], by[1]).map_err(unsent)?;
    let hit = approach(hand, aim, Contact::Pass)?;
    hand.holding(modifiers, |hand| {
        reached(hand.ui, aim, hit.at, Contact::Pass)?;
        hand.scroll(hit.at, by).map_err(|error| hand.failed(error))
    })?;
    Ok(hit)
}

/// Checks that `id` is still there and that a drop would not go to another
/// component when the button is released `at` a point. It may have made room
/// for what is dragged, and what it is in may take the drop for it.
pub(super) fn takes_drop(ui: &Runtime, id: u64, at: Point) -> Result<(), Stop> {
    let window = ui.current_window();
    let there = record(ui, id);
    if !there.is_some_and(|there| there.visible && there.window == window.id()) {
        return Err(InputRefusal::Gone.into());
    }
    let drag = ui.inspect().drag;
    let drag = drag.filter(|drag| drag.accepted.is_some());
    let state = ui.interaction_state();
    let by = match drag.and_then(|drag| drag.target) {
        Some(target) => target,
        // What has the pointer gets the release, or a drag that nobody takes ends.
        None if state.pointer_captured || state.dragging => return Ok(()),
        None => match ui.press_target(&window, at) {
            // What was pressed did not take the pointer, so the release goes to
            // whatever is here.
            Ok(PressTarget::Component(hit)) => ui.inspection_id(&hit).map_err(unsent)?,
            // Something opened on the way. It hides what the release would reach.
            Ok(PressTarget::Dismisses(surface) | PressTarget::Blocked { surface, .. }) => {
                ui.inspection_id(&surface).map_err(unsent)?
            }
            _ => return Ok(()),
        },
    };
    let is_in = |inner, outer| lineage(ui, inner).iter().any(|record| record.id == outer);
    if is_in(by, id) || is_in(id, by) {
        Ok(())
    } else {
        Err(InputRefusal::Covered { by }.into())
    }
}
