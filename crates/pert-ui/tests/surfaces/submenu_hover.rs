//! How the pointer opens submenus: by default a row's submenu opens once the
//! pointer has rested on the row for `SubmenuOpening::HOVER_DELAY` and closes
//! once it has rested as long on another row; rows the pointer only crosses
//! change nothing. `SubmenuOpening::Click` leaves opening to a click or a
//! key. Driven through the public facade with the runtime's own clock.
use crate::support;
use pert_ui::testing::Driver;
use pert_ui::*;
use std::time::Duration;
use support::{find, press, settle};

fn ui() -> Runtime {
    let ui = Runtime::new();
    ui.set_viewport(Viewport::new(600.0, 400.0, 1.0).unwrap())
        .unwrap();
    ui
}
#[track_caller]
fn move_to(ui: &mut Runtime, at: (f32, f32)) {
    let at = Point::new(at.0, at.1).unwrap();
    ui.pointer_input(PointerEvent::new(at, PointerKind::Move))
        .unwrap();
    settle(ui);
}
/// Lets `time` pass, which runs the timers that fall due.
#[track_caller]
fn wait(ui: &mut Runtime, time: Duration) {
    ui.flush(ui.now() + time).unwrap();
    settle(ui);
}
#[track_caller]
fn part(ui: &Runtime, owner: &WidgetId, name: &str) -> WidgetId {
    ui.find_exposed_part(owner, name)
        .unwrap()
        .unwrap_or_else(|| panic!("no part {name:?}"))
}
#[track_caller]
fn items(ui: &mut Runtime, list: &WidgetId) -> Vec<SemanticItem> {
    Driver::new(ui).semantics(list).unwrap().items
}
/// The middle of the visible row of `list` named `name`, in window pixels.
#[track_caller]
fn row(ui: &mut Runtime, list: &WidgetId, name: &str) -> (f32, f32) {
    let [x, y, w, h] = items(ui, list)
        .into_iter()
        .find(|item| item.name.as_deref() == Some(name))
        .and_then(|item| item.bounds)
        .unwrap_or_else(|| panic!("no visible row {name:?}"));
    (x + w / 2.0, y + h / 2.0)
}
#[track_caller]
fn highlight(ui: &mut Runtime, list: &WidgetId) -> Option<String> {
    items(ui, list)
        .into_iter()
        .find(|item| item.selected)
        .and_then(|item| item.name)
}
/// Whether the submenu of the row named `name` is open.
#[track_caller]
fn open(ui: &mut Runtime, list: &WidgetId, name: &str) -> bool {
    items(ui, list)
        .into_iter()
        .find(|item| item.name.as_deref() == Some(name))
        .and_then(|item| item.expanded)
        .unwrap_or_else(|| panic!("row {name:?} opens no submenu"))
}

fn leaf(name: &str) -> MenuItem {
    MenuItem::new(name.to_lowercase(), name, |_| Ok(()))
}
fn rows() -> Vec<MenuItem> {
    vec![
        leaf("New"),
        MenuItem::submenu("recent", "Recent", vec![leaf("One"), leaf("Two")]),
        leaf("Save"),
        MenuItem::submenu("export", "Export", vec![leaf("Image")]),
        leaf("Quit"),
    ]
}
struct Fixture {
    menu: WidgetId,
    items: WidgetId,
}
/// Mounts a menu described by `describe` and opens it from its trigger by key.
fn mount(ui: &mut Runtime, describe: impl FnOnce(Menu) -> Menu) -> Fixture {
    let menu = describe(Menu::new(ui, "File", rows()).unwrap());
    let root = ui
        .mount_tree(Element::new(
            "root",
            Column::new([Element::new("menu", menu)]),
        ))
        .unwrap();
    settle(ui);
    let menu = find(ui, &root, "menu").unwrap();
    let trigger = part(ui, &menu, "trigger");
    ui.focus(&trigger).unwrap();
    press(ui, KeyCode::Enter);
    Fixture {
        items: part(ui, &menu, "items"),
        menu,
    }
}
const DELAY: Duration = SubmenuOpening::HOVER_DELAY;
const SHORT: Duration = Duration::from_millis(100);

#[test]
fn a_resting_pointer_opens_a_submenu_after_the_delay() {
    let mut ui = ui();
    let menu = mount(&mut ui, |menu| menu);
    let recent = row(&mut ui, &menu.items, "Recent");
    move_to(&mut ui, recent);
    assert_eq!(highlight(&mut ui, &menu.items).as_deref(), Some("Recent"));
    wait(&mut ui, SHORT);
    assert!(
        !open(&mut ui, &menu.items, "Recent"),
        "not before the delay"
    );
    wait(&mut ui, DELAY);
    assert!(open(&mut ui, &menu.items, "Recent"));
    assert_eq!(ui.next_deadline(), None, "the timer is one-shot");
}

#[test]
fn rows_the_pointer_only_crosses_open_and_close_nothing() {
    let mut ui = ui();
    let menu = mount(&mut ui, |menu| menu);
    let recent = row(&mut ui, &menu.items, "Recent");
    let save = row(&mut ui, &menu.items, "Save");
    let export = row(&mut ui, &menu.items, "Export");
    move_to(&mut ui, recent);
    wait(&mut ui, DELAY);
    assert!(open(&mut ui, &menu.items, "Recent"));
    // On the way into the open submenu the pointer crosses two rows.
    move_to(&mut ui, save);
    wait(&mut ui, SHORT);
    move_to(&mut ui, export);
    wait(&mut ui, SHORT);
    assert_eq!(highlight(&mut ui, &menu.items).as_deref(), Some("Export"));
    let submenu = part(&ui, &menu.menu, "submenu/recent");
    let nested = part(&ui, &submenu, "items");
    let two = row(&mut ui, &nested, "Two");
    move_to(&mut ui, two);
    // The level's highlight returns to the row whose submenu is open, and
    // the rest that was pending on Export never happens.
    assert_eq!(highlight(&mut ui, &menu.items).as_deref(), Some("Recent"));
    wait(&mut ui, DELAY * 2);
    assert!(open(&mut ui, &menu.items, "Recent"));
    assert!(!open(&mut ui, &menu.items, "Export"));
    assert_eq!(highlight(&mut ui, &nested).as_deref(), Some("Two"));
}

#[test]
fn resting_on_another_row_replaces_or_closes_the_open_submenu() {
    let mut ui = ui();
    let menu = mount(&mut ui, |menu| menu);
    let recent = row(&mut ui, &menu.items, "Recent");
    let export = row(&mut ui, &menu.items, "Export");
    let quit = row(&mut ui, &menu.items, "Quit");
    move_to(&mut ui, recent);
    wait(&mut ui, DELAY);
    move_to(&mut ui, export);
    wait(&mut ui, DELAY);
    assert!(!open(&mut ui, &menu.items, "Recent"));
    assert!(open(&mut ui, &menu.items, "Export"));
    // A row without a submenu closes the open one.
    move_to(&mut ui, quit);
    wait(&mut ui, SHORT);
    assert!(open(&mut ui, &menu.items, "Export"), "not before the delay");
    wait(&mut ui, DELAY);
    assert!(!open(&mut ui, &menu.items, "Export"));
    assert_eq!(highlight(&mut ui, &menu.items).as_deref(), Some("Quit"));
}

#[test]
fn a_key_cancels_a_pending_opening() {
    let mut ui = ui();
    let menu = mount(&mut ui, |menu| menu);
    let recent = row(&mut ui, &menu.items, "Recent");
    move_to(&mut ui, recent);
    wait(&mut ui, SHORT);
    press(&mut ui, KeyCode::ArrowDown);
    assert_eq!(highlight(&mut ui, &menu.items).as_deref(), Some("Save"));
    wait(&mut ui, DELAY * 2);
    assert!(!open(&mut ui, &menu.items, "Recent"));
    assert_eq!(highlight(&mut ui, &menu.items).as_deref(), Some("Save"));
}

#[test]
fn a_key_in_an_open_submenu_voids_the_rest_pending_on_its_parent() {
    let mut ui = ui();
    let menu = mount(&mut ui, |menu| menu);
    let recent = row(&mut ui, &menu.items, "Recent");
    let export = row(&mut ui, &menu.items, "Export");
    move_to(&mut ui, recent);
    wait(&mut ui, DELAY);
    assert!(open(&mut ui, &menu.items, "Recent"));
    // The pointer rests on Export while the keyboard navigates the open
    // submenu, which has focus: the key press goes to that list alone.
    move_to(&mut ui, export);
    wait(&mut ui, SHORT);
    press(&mut ui, KeyCode::ArrowDown);
    wait(&mut ui, DELAY * 2);
    assert!(open(&mut ui, &menu.items, "Recent"));
    assert!(!open(&mut ui, &menu.items, "Export"));
    let submenu = part(&ui, &menu.menu, "submenu/recent");
    let nested = part(&ui, &submenu, "items");
    assert_eq!(highlight(&mut ui, &nested).as_deref(), Some("Two"));
}

#[test]
fn a_modified_key_cancels_a_pending_opening_too() {
    let mut ui = ui();
    let menu = mount(&mut ui, |menu| menu);
    let recent = row(&mut ui, &menu.items, "Recent");
    move_to(&mut ui, recent);
    wait(&mut ui, SHORT);
    // The chord is left to command bindings and moves no highlight, so
    // only the cancellation keeps the submenu closed.
    ui.key_input(KeyCode::ControlLeft, KeyAction::Press)
        .unwrap();
    press(&mut ui, KeyCode::ArrowDown);
    ui.key_input(KeyCode::ControlLeft, KeyAction::Release)
        .unwrap();
    assert_eq!(highlight(&mut ui, &menu.items).as_deref(), Some("Recent"));
    wait(&mut ui, DELAY * 2);
    assert!(!open(&mut ui, &menu.items, "Recent"));
}

/// A menu whose Recent submenu follows `allowed`, with a separator after it
/// and a Save row captioned `save`, inside a column that can redescribe it.
fn guarded(ui: &Runtime, allowed: &Signal<bool>, save: &str) -> Vec<Element> {
    let rows = vec![
        leaf("New"),
        MenuItem::submenu("recent", "Recent", vec![leaf("One")]).enabled(allowed.read_only()),
        MenuItem::separator(),
        MenuItem::new("save", save, |_| Ok(())),
    ];
    vec![Element::new("menu", Menu::new(ui, "File", rows).unwrap())]
}
fn mount_guarded(ui: &mut Runtime, allowed: &Signal<bool>) -> (WidgetId, Fixture) {
    let children = guarded(ui, allowed, "Save");
    let root = ui
        .mount_tree(Element::new("root", Column::new(children)))
        .unwrap();
    settle(ui);
    let menu = find(ui, &root, "menu").unwrap();
    let trigger = part(ui, &menu, "trigger");
    ui.focus(&trigger).unwrap();
    press(ui, KeyCode::Enter);
    let fixture = Fixture {
        items: part(ui, &menu, "items"),
        menu,
    };
    (root, fixture)
}

#[test]
fn a_rest_does_not_open_a_submenu_whose_permission_was_revoked_meanwhile() {
    let mut ui = ui();
    let allowed = ui.signal(true);
    let (_, menu) = mount_guarded(&mut ui, &allowed);
    let recent = row(&mut ui, &menu.items, "Recent");
    move_to(&mut ui, recent);
    wait(&mut ui, SHORT);
    // The timer falls due in the same flush that would observe the change.
    allowed.set(false).unwrap();
    ui.flush(ui.now() + DELAY).unwrap();
    settle(&mut ui);
    assert!(!open(&mut ui, &menu.items, "Recent"));
}

#[test]
fn moving_on_to_a_separator_ends_the_rest() {
    let mut ui = ui();
    let allowed = ui.signal(true);
    let (_, menu) = mount_guarded(&mut ui, &allowed);
    let recent = row(&mut ui, &menu.items, "Recent");
    let save = row(&mut ui, &menu.items, "Save");
    move_to(&mut ui, recent);
    wait(&mut ui, SHORT);
    // The separator's band lies between the two rows.
    move_to(&mut ui, (recent.0, (recent.1 + save.1) / 2.0));
    assert_eq!(highlight(&mut ui, &menu.items).as_deref(), Some("Recent"));
    wait(&mut ui, DELAY * 2);
    assert!(!open(&mut ui, &menu.items, "Recent"));
    // Back on the row, a new rest begins.
    move_to(&mut ui, recent);
    wait(&mut ui, DELAY);
    assert!(open(&mut ui, &menu.items, "Recent"));
}

#[test]
fn a_redescription_of_another_row_does_not_lose_the_rest() {
    let mut ui = ui();
    let allowed = ui.signal(true);
    let (root, menu) = mount_guarded(&mut ui, &allowed);
    let recent = row(&mut ui, &menu.items, "Recent");
    move_to(&mut ui, recent);
    wait(&mut ui, SHORT);
    let next = guarded(&ui, &allowed, "Save all");
    ui.reconcile_children(&root, next).unwrap();
    settle(&mut ui);
    assert_eq!(row(&mut ui, &menu.items, "Recent"), recent);
    // The pointer has not moved; the rest starts over and completes.
    wait(&mut ui, DELAY);
    assert!(open(&mut ui, &menu.items, "Recent"));
}

#[test]
fn a_pointer_parked_under_a_menu_opened_by_key_opens_no_submenu() {
    let mut ui = ui();
    let menu = mount(&mut ui, |menu| menu);
    let recent = row(&mut ui, &menu.items, "Recent");
    press(&mut ui, KeyCode::Escape);
    move_to(&mut ui, recent);
    let trigger = part(&ui, &menu.menu, "trigger");
    ui.focus(&trigger).unwrap();
    press(&mut ui, KeyCode::Enter);
    wait(&mut ui, DELAY * 2);
    assert_eq!(highlight(&mut ui, &menu.items).as_deref(), Some("New"));
    assert!(!open(&mut ui, &menu.items, "Recent"));
}

#[test]
fn click_opening_waits_for_a_click() {
    let mut ui = ui();
    let menu = mount(&mut ui, |menu| menu.submenu_opening(SubmenuOpening::Click));
    let recent = row(&mut ui, &menu.items, "Recent");
    let quit = row(&mut ui, &menu.items, "Quit");
    move_to(&mut ui, recent);
    assert_eq!(ui.next_deadline(), None, "no timer is armed");
    wait(&mut ui, DELAY * 2);
    assert_eq!(highlight(&mut ui, &menu.items).as_deref(), Some("Recent"));
    assert!(!open(&mut ui, &menu.items, "Recent"));
    Driver::new(&mut ui).click_item(&menu.items, 1).unwrap();
    assert!(open(&mut ui, &menu.items, "Recent"));
    // Resting elsewhere does not close it either.
    move_to(&mut ui, quit);
    wait(&mut ui, DELAY * 2);
    assert!(open(&mut ui, &menu.items, "Recent"));
}

#[test]
fn a_menu_bar_takes_the_setting_for_every_menu() {
    for (opening, opens) in [
        (SubmenuOpening::Hover, true),
        (SubmenuOpening::Click, false),
    ] {
        let mut ui = ui();
        let bar = MenuBar::new(&ui, vec![MenuItem::submenu("file", "File", rows())])
            .unwrap()
            .submenu_opening(opening);
        let root = ui.mount_tree(Element::new("bar", bar)).unwrap();
        settle(&mut ui);
        let title = part(&ui, &root, "title/file");
        Driver::new(&mut ui).click(&title).unwrap();
        let list = part(&ui, &title, "items");
        let recent = row(&mut ui, &list, "Recent");
        move_to(&mut ui, recent);
        wait(&mut ui, DELAY);
        assert_eq!(open(&mut ui, &list, "Recent"), opens, "{opening:?}");
    }
}
