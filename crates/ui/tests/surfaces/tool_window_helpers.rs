//! What the tool window tests share: a runtime, the tool windows they
//! describe, and how they read and drive the mounted layout.
pub use crate::support::{press, settle as flush, widget as find};
use pert_ui::*;
use std::{cell::RefCell, rc::Rc};

pub type Log = Rc<RefCell<Vec<ToolWindowChange>>>;

pub fn ui() -> Runtime {
    crate::support::sized_runtime(800.0, 600.0)
}

pub fn button(key: &str) -> Element {
    Element::new(key, Button::new(key, |_| Ok(())))
}

/// A tool window on `edge` whose content is a button keyed `{key}-body`.
pub fn window(key: &str, edge: ToolEdge) -> ToolWindow {
    ToolWindow::new(key, format!("{key} title"), button(&format!("{key}-body")))
        .icon(Icon::Folder)
        .edge(edge)
}

/// `layout` with every change it reports written to `log`.
pub fn logged(layout: ToolWindowLayout, log: &Log) -> ToolWindowLayout {
    let log = log.clone();
    layout.on_change(move |_, change| {
        log.borrow_mut().push(change.clone());
        Ok(())
    })
}

pub fn shown(ui: &Runtime, key: &str) -> bool {
    ui.inspect()
        .components
        .iter()
        .any(|component| component.key == key && component.visible)
}

#[track_caller]
pub fn rect(ui: &Runtime, root: &WidgetId, key: &str) -> Rect {
    ui.bounds(&find(ui, root, key)).unwrap().unwrap()
}

#[track_caller]
pub fn details(ui: &Runtime, key: &str) -> ComponentDetails {
    ui.inspect()
        .components
        .into_iter()
        .find(|component| component.key == key)
        .unwrap_or_else(|| panic!("no component keyed {key}"))
        .details
}

#[track_caller]
pub fn property(ui: &Runtime, key: &str, name: &str) -> InspectValue {
    details(ui, key)
        .properties
        .remove(name)
        .unwrap_or_else(|| panic!("{key} has no {name}"))
}

/// A layout's own child, not one of a nested layout.
#[track_caller]
pub fn child(ui: &Runtime, layout: &WidgetId, key: &str) -> WidgetId {
    ui.children(layout)
        .unwrap()
        .into_iter()
        .find(|child| ui.key(child).unwrap() == key)
        .unwrap_or_else(|| panic!("{key} is not a child"))
}

/// The bounds of a layout's own child.
#[track_caller]
pub fn child_rect(ui: &Runtime, layout: &WidgetId, key: &str) -> Rect {
    ui.bounds(&child(ui, layout, key)).unwrap().unwrap()
}

/// Opens a panel's options menu from the keyboard.
pub fn open_options(ui: &mut Runtime, root: &WidgetId, panel: &str) {
    let options = find(ui, &find(ui, root, panel), "options");
    let trigger = find(ui, &options, "button");
    ui.focus(&trigger).unwrap();
    flush(ui);
    press(ui, KeyCode::Enter);
}
