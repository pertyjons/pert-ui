//! Input and lookups the interaction steps share. Each fails with a message
//! that names what was not found or not accepted.
use super::{Outcome, Scene};
use pert_ui::ComponentInspection;
use pert_ui::component::*;
use pert_ui::prelude::*;
use pert_ui::testing::Driver;

pub(super) fn ensure(holds: bool, message: impl FnOnce() -> String) -> Outcome {
    if holds { Ok(()) } else { Err(message()) }
}

pub(super) fn failed(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// The component keyed `key` below (or at) `root`; a missing or repeated key
/// fails the step instead of retargeting it.
pub(super) fn find(ui: &Runtime, root: &WidgetId, key: &str) -> Result<WidgetId, String> {
    if ui.key(root).map_err(failed)? == key {
        return Ok(root.clone());
    }
    ui.find_descendant(root, key)
        .map_err(|error| format!("looking up {key}: {error}"))?
        .ok_or_else(|| format!("no component keyed {key}"))
}

/// The mounted gallery page keyed `key`, found through its category's stack.
pub(crate) fn page(ui: &Runtime, root: &WidgetId, key: &str) -> Result<WidgetId, String> {
    let top = find(ui, root, "gallery-tabs")?;
    for view in ui.children(&top).map_err(failed)? {
        let strip = find(ui, &view, "category-pages")?;
        for page in ui.children(&strip).map_err(failed)? {
            if ui.key(&page).map_err(failed)? == key {
                return Ok(page);
            }
        }
    }
    Err(format!("no gallery page {key}"))
}

/// Shows a page through the reveal contract, as a link or command would.
pub(super) fn show(ui: &mut Runtime, scene: &Scene, key: &str) -> Outcome {
    let target = page(ui, &scene.root, key)?;
    let outcome = ui.reveal(&target).map_err(failed)?;
    ensure(outcome.is_revealed(), || format!("page {key}: {outcome:?}"))
}

/// Whether a page is the one the gallery shows: its category's stack selects
/// it and the top stack selects that category. Retained bounds are not
/// evidence, since a hidden page keeps its last allocation.
pub(super) fn shown_page(ui: &Runtime, scene: &Scene, key: &str) -> Result<bool, String> {
    page(ui, &scene.root, key)?;
    Ok(place(ui)?.1 == key)
}

/// The `text` property of every component keyed `key`.
pub(super) fn texts(ui: &Runtime, key: &str) -> Vec<String> {
    ui.inspect()
        .components
        .into_iter()
        .filter(|component| component.key == key)
        .filter_map(|component| match component.details.properties.get("text") {
            Some(InspectValue::Text(text)) => Some(text.clone()),
            _ => None,
        })
        .collect()
}

pub(super) fn expect_texts(ui: &Runtime, key: &str, expected: &str) -> Outcome {
    let found = texts(ui, key);
    ensure(found == [expected], || {
        format!("{key} shows {found:?}, expected {expected:?}")
    })
}

/// The inspected details of the visible component keyed `key`.
pub(super) fn details(ui: &Runtime, key: &str) -> Result<ComponentDetails, String> {
    ui.inspect()
        .components
        .into_iter()
        .find(|component| component.key == key && component.visible)
        .map(|component| component.details)
        .ok_or_else(|| format!("no visible component keyed {key}"))
}

pub(super) fn property(
    ui: &Runtime,
    key: &str,
    name: &str,
) -> Result<Option<InspectValue>, String> {
    Ok(details(ui, key)?.properties.get(name).cloned())
}

pub(super) fn visible(ui: &Runtime, key: &str) -> bool {
    ui.inspect()
        .components
        .iter()
        .any(|component| component.key == key && component.visible)
}

pub(super) fn focused_key(ui: &Runtime) -> Result<String, String> {
    let focused = ui.focused().ok_or("nothing has focus")?;
    Ok(ui.key(&focused).map_err(failed)?.to_owned())
}

pub(super) fn expect_focus(ui: &Runtime, key: &str) -> Outcome {
    let found = focused_key(ui)?;
    ensure(found == key, || {
        format!("{found} has focus, expected {key}")
    })
}

/// The category and page the gallery shows, from the stacks' selections.
pub(super) fn place(ui: &Runtime) -> Result<(String, String), String> {
    let components = ui.inspect().components;
    let selected =
        |component: &ComponentInspection| match component.details.properties.get("selected") {
            Some(InspectValue::Text(key)) => Some(key.clone()),
            _ => None,
        };
    let category = components
        .iter()
        .find(|component| component.key == "gallery-tabs")
        .and_then(selected)
        .ok_or("the gallery shows no category")?;
    let page = components
        .iter()
        .find(|component| {
            component.key == "category-pages"
                && component
                    .path
                    .as_ref()
                    .is_some_and(|path| path.contains(&category))
        })
        .and_then(selected)
        .ok_or("the category shows no page")?;
    Ok((category, page))
}

/// Flushes at the runtime's current time, so its clock stays where it is.
pub(super) fn settle(ui: &mut Runtime) -> Outcome {
    ui.flush(ui.now()).map(|_| ()).map_err(failed)
}

/// A press and release of `code` on the native keyboard path.
pub(super) fn key(ui: &mut Runtime, code: KeyCode) -> Outcome {
    for action in [KeyAction::Press, KeyAction::Release] {
        ui.command_key_input(CommandKeyInput::new(code, action, CommandKey::Named(code)))
            .map_err(failed)?;
    }
    Ok(())
}

/// Presses Escape while tooltip help is shown anywhere in the window, which
/// takes an unmodified Escape before any editor.
pub(super) fn dismiss_help(ui: &mut Runtime) -> Outcome {
    let shown = |ui: &Runtime| {
        ui.inspect().components.iter().any(|c| {
            c.visible
                && c.details.properties.get("presentation_layer")
                    == Some(&InspectValue::Text("Tooltip".into()))
        })
    };
    for _ in 0..4 {
        if !shown(ui) {
            return Ok(());
        }
        key(ui, KeyCode::Escape)?;
        settle(ui)?;
    }
    Err("tooltip help stayed shown after Escape".into())
}

/// The modifier state the window system would report while `keys` are held.
pub(super) fn reported(keys: &[KeyCode]) -> Modifiers {
    let held = |options: &[KeyCode]| keys.iter().any(|key| options.contains(key));
    Modifiers {
        shift: held(&[KeyCode::ShiftLeft, KeyCode::ShiftRight]),
        control: held(&[KeyCode::ControlLeft, KeyCode::ControlRight]),
        alt: held(&[KeyCode::AltLeft, KeyCode::AltRight]),
        super_key: held(&[KeyCode::SuperLeft, KeyCode::SuperRight]),
    }
}

/// `code` pressed while `modifiers` are held, all on the native keyboard path,
/// so command bindings route as they do on the desktop. Like the `App`, the
/// chord also reports the modifier state the window system would send: in a
/// native window the last reported state decides shortcut matching, and no
/// physical key is held there.
pub(super) fn chord(
    ui: &mut Runtime,
    modifiers: &[KeyCode],
    code: KeyCode,
    base: CommandKey,
) -> Outcome {
    for &modifier in modifiers {
        ui.command_key_input(CommandKeyInput::new(
            modifier,
            KeyAction::Press,
            CommandKey::Named(modifier),
        ))
        .map_err(failed)?;
    }
    ui.native_modifiers(reported(modifiers)).map_err(failed)?;
    for action in [KeyAction::Press, KeyAction::Release] {
        ui.command_key_input(CommandKeyInput::new(code, action, base))
            .map_err(failed)?;
    }
    for &modifier in modifiers.iter().rev() {
        ui.command_key_input(CommandKeyInput::new(
            modifier,
            KeyAction::Release,
            CommandKey::Named(modifier),
        ))
        .map_err(failed)?;
    }
    ui.native_modifiers(Modifiers::default()).map_err(failed)
}

pub(super) fn type_text(ui: &mut Runtime, text: &str) -> Outcome {
    ui.text_input(text).map_err(failed)
}

/// The center of a presented component, in window-logical coordinates.
pub(super) fn center(ui: &Runtime, id: &WidgetId) -> Result<Point, String> {
    let bounds = ui.bounds(id).map_err(failed)?;
    Ok(bounds.ok_or("the target is not presented")?.center())
}

pub(super) fn pointer(ui: &mut Runtime, at: Point, kind: PointerKind) -> Outcome {
    ui.pointer_input(PointerEvent::new(at, kind))
        .map(|_| ())
        .map_err(failed)
}

/// Moves to the target's center, then presses and releases the primary button.
pub(super) fn click(ui: &mut Runtime, id: &WidgetId) -> Outcome {
    let at = center(ui, id)?;
    pointer(ui, at, PointerKind::Move)?;
    pointer(ui, at, PointerKind::Press(PointerButton::Primary))?;
    pointer(ui, at, PointerKind::Release(PointerButton::Primary))
}

/// Drags with the primary button from `start` through `path` and releases it at
/// the last place there.
pub(super) fn drag(ui: &mut Runtime, start: Point, path: &[Point]) -> Outcome {
    pointer(ui, start, PointerKind::Move)?;
    pointer(ui, start, PointerKind::Press(PointerButton::Primary))?;
    for &at in path {
        pointer(ui, at, PointerKind::Move)?;
    }
    let end = path.last().copied().unwrap_or(start);
    pointer(ui, end, PointerKind::Release(PointerButton::Primary))
}

/// Scrolls the target into view when it can be, as a tester's click does.
pub(super) fn revealed(ui: &mut Runtime, id: &WidgetId) -> Outcome {
    match ui.reveal(id).map_err(failed)? {
        RevealOutcome::Refused(refusal) => Err(format!("the target was not revealed: {refusal:?}")),
        RevealOutcome::Unmounted => Err("the target is not mounted".into()),
        _ => Ok(()),
    }
}

/// Presses and releases the primary button at `at`, then flushes at the
/// runtime's current time.
///
/// The driver's own actions are not used for this: each ends
/// by advancing the runtime's clock one test frame, and in the native run the
/// window loop owns the clock, so a later real-time flush would be refused as
/// a reversed clock.
pub(super) fn press(ui: &mut Runtime, at: Point) -> Outcome {
    pointer(ui, at, PointerKind::Press(PointerButton::Primary))?;
    pointer(ui, at, PointerKind::Release(PointerButton::Primary))?;
    settle(ui)
}

/// Reveals the target, clicks its center and flushes, leaving the clock alone.
pub(super) fn click_settled(ui: &mut Runtime, id: &WidgetId) -> Outcome {
    revealed(ui, id)?;
    let at = center(ui, id)?;
    press(ui, at)
}

/// The index of the semantic item of `id` called `name`.
pub(super) fn item_named(
    ui: &mut Runtime,
    id: &WidgetId,
    name: &str,
) -> Result<Option<usize>, String> {
    let semantics = Driver::new(ui).semantics(id).map_err(failed)?;
    let mut items = semantics.items.iter();
    Ok(items.position(|item| item.name.as_deref() == Some(name)))
}

/// Reveals the target, clicks the center of its semantic item `index` and
/// flushes, leaving the clock alone.
pub(super) fn click_item(ui: &mut Runtime, id: &WidgetId, index: usize) -> Outcome {
    revealed(ui, id)?;
    let [x, y, width, height] = Driver::new(ui)
        .semantics(id)
        .map_err(failed)?
        .items
        .get(index)
        .ok_or_else(|| format!("the target has no item {index}"))?
        .bounds
        .ok_or_else(|| format!("item {index} has no bounds"))?;
    let bounds = Rect::new(x, y, width, height).map_err(failed)?;
    press(ui, bounds.center())
}
