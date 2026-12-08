//! The scrollbar of a dropdown or menu list longer than it shows: painted
//! while the rows overflow, dragged by its thumb, and never choosing the row
//! under it.
use crate::support;
use pert_ui::*;
use std::{cell::Cell, rc::Rc, time::Duration};
use support::{find, press};

fn ui() -> Runtime {
    let ui = Runtime::new();
    ui.set_viewport(Viewport::new(600.0, 500.0, 1.0).unwrap())
        .unwrap();
    ui
}

fn point(ui: &mut Runtime, x: f32, y: f32, kind: PointerKind) {
    ui.pointer_input(PointerEvent::new(Point::new(x, y).unwrap(), kind))
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
}

/// The open list: its bounds, scroll offset and largest scroll offset.
fn list(ui: &Runtime) -> ([f32; 4], f64, f64) {
    let number = |component: &ComponentInspection, name: &str| match component
        .details
        .properties
        .get(name)
    {
        Some(InspectValue::Number(value)) => Some(*value),
        _ => None,
    };
    ui.inspect()
        .components
        .iter()
        .filter(|component| component.visible)
        .find_map(|component| {
            Some((
                component.details.box_model.border_box?,
                number(component, "scroll_offset")?,
                number(component, "scroll_maximum")?,
            ))
        })
        .expect("an open list")
}

fn thumb_painted(ui: &mut Runtime) -> bool {
    let palette = Palette::dark();
    let colors = [
        palette.color(ColorRole::ScrollbarThumb),
        palette.color(ColorRole::ScrollbarThumbHover),
    ];
    ui.paint().unwrap().commands().iter().any(
        |command| matches!(command, DrawCommand::FillRect { color, .. } if colors.contains(color)),
    )
}

/// Presses in the list's scrollbar lane at the top, drags to its bottom and
/// releases there, asserting the list scrolled to its end without closing.
fn drag_the_thumb_to_the_end(ui: &mut Runtime) {
    let ([x, y, width, height], offset, maximum) = list(ui);
    assert_eq!(offset, 0.0);
    assert!(maximum > 0.0, "the rows overflow");
    assert!(thumb_painted(ui));
    let lane = x + width - 2.0;
    point(ui, lane, y + 4.0, PointerKind::Move);
    point(
        ui,
        lane,
        y + 4.0,
        PointerKind::Press(PointerButton::Primary),
    );
    point(ui, lane, y + height / 2.0, PointerKind::Move);
    let (_, halfway, _) = list(ui);
    assert!(
        halfway > 0.0 && halfway < maximum,
        "the thumb follows the pointer: {halfway} of {maximum}"
    );
    point(ui, lane, y + height + 40.0, PointerKind::Move);
    point(
        ui,
        lane,
        y + height + 40.0,
        PointerKind::Release(PointerButton::Primary),
    );
    let (_, end, _) = list(ui);
    assert_eq!(end, maximum, "dragged past the end, it stops at the end");
}

#[test]
fn a_long_dropdown_shows_a_scrollbar_whose_thumb_drags_without_choosing() {
    let mut ui = ui();
    let value = ui.signal(0);
    let root = ui
        .mount_tree(Element::new(
            "root",
            Column::new([Element::new(
                "dropdown",
                Select::new(
                    &ui,
                    value.clone(),
                    (0..20).map(|index| Choice::new(index, format!("Option {index}"))),
                )
                .unwrap(),
            )]),
        ))
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    assert!(!thumb_painted(&mut ui), "nothing scrolls while closed");
    let dropdown = find(&ui, &root, "select").unwrap();
    ui.focus(&dropdown).unwrap();
    press(&mut ui, KeyCode::Enter);
    drag_the_thumb_to_the_end(&mut ui);
    assert_eq!(value.get().unwrap(), 0, "the drag chose nothing");
    // The list is still open, and a row chooses as before.
    let ([x, y, width, _], ..) = list(&ui);
    point(&mut ui, x + width / 2.0, y + 6.0, PointerKind::Move);
    point(
        &mut ui,
        x + width / 2.0,
        y + 6.0,
        PointerKind::Press(PointerButton::Primary),
    );
    point(
        &mut ui,
        x + width / 2.0,
        y + 6.0,
        PointerKind::Release(PointerButton::Primary),
    );
    assert!(value.get().unwrap() >= 12, "a row near the end was chosen");
}

#[test]
fn a_short_list_has_no_scrollbar() {
    let mut ui = ui();
    let value = ui.signal(0);
    let root = ui
        .mount_tree(Element::new(
            "root",
            Column::new([Element::new(
                "dropdown",
                Select::new(
                    &ui,
                    value,
                    (0..5).map(|index| Choice::new(index, format!("Option {index}"))),
                )
                .unwrap(),
            )]),
        ))
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    let dropdown = find(&ui, &root, "select").unwrap();
    ui.focus(&dropdown).unwrap();
    press(&mut ui, KeyCode::Enter);
    let (_, offset, maximum) = list(&ui);
    assert_eq!((offset, maximum), (0.0, 0.0));
    assert!(!thumb_painted(&mut ui));
}

#[test]
fn a_long_menu_shows_a_scrollbar_whose_thumb_drags_without_running_a_row() {
    let mut ui = ui();
    let ran = Rc::new(Cell::new(0));
    let items = (0..20)
        .map(|index| {
            let ran = ran.clone();
            MenuItem::new(
                format!("item-{index}"),
                format!("Item {index}"),
                move |_| {
                    ran.set(ran.get() + 1);
                    Ok(())
                },
            )
        })
        .collect();
    let menu = Menu::new(&ui, "Menu", items).unwrap();
    let root = ui
        .mount_tree(Element::new(
            "root",
            Column::new([Element::new("menu", menu)]),
        ))
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    let trigger = find(&ui, &root, "trigger").unwrap();
    ui.focus(&trigger).unwrap();
    press(&mut ui, KeyCode::Enter);
    drag_the_thumb_to_the_end(&mut ui);
    assert_eq!(ran.get(), 0, "the drag ran nothing");
    assert!(list(&ui).2 > 0.0, "the menu is still open");
}

/// A long menu whose first row follows `enabled`, opened.
fn long_menu(ui: &mut Runtime, enabled: &Signal<bool>) {
    let mut items: Vec<MenuItem> = (0..20)
        .map(|index| MenuItem::new(format!("item-{index}"), format!("Item {index}"), |_| Ok(())))
        .collect();
    items[0] = MenuItem::new("first", "First", |_| Ok(())).enabled(enabled.read_only());
    let menu = Menu::new(ui, "Menu", items).unwrap();
    let root = ui
        .mount_tree(Element::new(
            "root",
            Column::new([Element::new("menu", menu)]),
        ))
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    let trigger = find(ui, &root, "trigger").unwrap();
    ui.focus(&trigger).unwrap();
    press(ui, KeyCode::Enter);
}

#[test]
fn the_thumb_shows_that_it_can_be_dragged_only_under_the_pointer() {
    let mut ui = ui();
    let enabled = ui.signal(true);
    long_menu(&mut ui, &enabled);
    let palette = Palette::dark();
    let painted =
        |ui: &mut Runtime, role: ColorRole| {
            let color = palette.color(role);
            ui.paint().unwrap().commands().iter().any(
                |command| matches!(command, DrawCommand::FillRect { color: c, .. } if *c == color),
            )
        };
    assert!(painted(&mut ui, ColorRole::ScrollbarThumb));
    let ([x, y, width, height], ..) = list(&ui);
    point(
        &mut ui,
        x + width - 2.0,
        y + height / 2.0,
        PointerKind::Move,
    );
    assert!(painted(&mut ui, ColorRole::ScrollbarThumbHover));
    point(
        &mut ui,
        x + width / 2.0,
        y + height / 2.0,
        PointerKind::Move,
    );
    assert!(painted(&mut ui, ColorRole::ScrollbarThumb));
}

#[test]
fn keys_choose_nothing_during_a_thumb_drag_and_escape_leaves_no_drag_behind() {
    let mut ui = ui();
    let enabled = ui.signal(true);
    long_menu(&mut ui, &enabled);
    let ([x, y, width, height], ..) = list(&ui);
    let lane = x + width - 2.0;
    point(&mut ui, lane, y + 4.0, PointerKind::Move);
    point(
        &mut ui,
        lane,
        y + 4.0,
        PointerKind::Press(PointerButton::Primary),
    );
    point(&mut ui, lane, y + height / 2.0, PointerKind::Move);
    let (_, dragged, _) = list(&ui);
    assert!(dragged > 0.0);
    // Enter chooses nothing while the thumb is held.
    press(&mut ui, KeyCode::Enter);
    assert_eq!(list(&ui).1, dragged, "the menu is open and where it was");
    // Escape closes the menu, as it does during a held row press, and the
    // drag ends with it: opened again, the pointer drags nothing.
    press(&mut ui, KeyCode::Escape);
    point(
        &mut ui,
        lane,
        y + height / 2.0,
        PointerKind::Release(PointerButton::Primary),
    );
    press(&mut ui, KeyCode::Enter);
    assert_eq!(list(&ui).1, 0.0, "opened again from the top");
    point(&mut ui, lane, y + height - 4.0, PointerKind::Move);
    assert_eq!(list(&ui).1, 0.0);
}

#[test]
fn a_row_change_during_a_thumb_drag_ends_the_drag() {
    let mut ui = ui();
    let enabled = ui.signal(true);
    long_menu(&mut ui, &enabled);
    let ([x, y, width, height], ..) = list(&ui);
    let lane = x + width - 2.0;
    point(&mut ui, lane, y + 4.0, PointerKind::Move);
    point(
        &mut ui,
        lane,
        y + 4.0,
        PointerKind::Press(PointerButton::Primary),
    );
    point(&mut ui, lane, y + height / 3.0, PointerKind::Move);
    let (_, dragged, _) = list(&ui);
    assert!(dragged > 0.0);
    // A row's bound enablement changes while the thumb is held: the list
    // cancels its pending input, and with it the drag.
    enabled.set(false).unwrap();
    ui.flush(Duration::ZERO).unwrap();
    // The list shows its highlighted row again, wherever the thumb was.
    let (_, dragged, _) = list(&ui);
    point(&mut ui, lane, y + height - 4.0, PointerKind::Move);
    assert_eq!(
        list(&ui).1,
        dragged,
        "no drag is left to follow the pointer"
    );
    point(
        &mut ui,
        lane,
        y + height - 4.0,
        PointerKind::Release(PointerButton::Primary),
    );
    point(
        &mut ui,
        x + width / 2.0,
        y + height / 2.0,
        PointerKind::Move,
    );
    assert_eq!(list(&ui).1, dragged, "a later plain move scrolls nothing");
}
