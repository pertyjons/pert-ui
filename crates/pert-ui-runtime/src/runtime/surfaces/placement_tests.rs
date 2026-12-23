use super::{place_menu, place_notification, place_popover};
use crate::{Rect, layout::rect};

fn area(x: f32, y: f32, w: f32, h: f32) -> Rect {
    rect(x, y, w, h).unwrap()
}
fn window() -> Rect {
    area(0.0, 0.0, 400.0, 300.0)
}

#[test]
fn a_popover_takes_the_side_with_room_and_is_cut_to_it() {
    let place = |anchor: Rect, w: f32, h: f32| {
        place_popover(anchor, area(0.0, 0.0, w, h), window())
            .unwrap()
            .values()
    };
    let high = area(50.0, 40.0, 60.0, 20.0);
    let low = area(50.0, 240.0, 60.0, 20.0);
    assert_eq!(place(high, 100.0, 80.0), [50.0, 60.0, 100.0, 80.0]);
    assert_eq!(place(low, 100.0, 80.0), [50.0, 160.0, 100.0, 80.0]);
    assert_eq!(place(high, 100.0, 290.0), [50.0, 60.0, 100.0, 240.0]);
    assert_eq!(place(low, 100.0, 290.0), [50.0, 0.0, 100.0, 240.0]);
    assert_eq!(place(high, 380.0, 80.0), [20.0, 60.0, 380.0, 80.0]);
}

#[test]
fn a_menu_moves_into_the_window_and_a_submenu_flips() {
    let item = area(250.0, 100.0, 100.0, 20.0);
    let wanted = area(350.0, 280.0, 120.0, 60.0);
    let place = |from| place_menu(wanted, from, window()).unwrap().values();
    assert_eq!(place(None), [280.0, 240.0, 120.0, 60.0]);
    assert_eq!(place(Some(item)), [130.0, 240.0, 120.0, 60.0]);
    let roomy = area(150.0, 100.0, 120.0, 60.0);
    assert_eq!(place_menu(roomy, Some(item), window()).unwrap(), roomy);
}

#[test]
fn notifications_sit_in_the_bottom_right_corner() {
    let place = |w, h| {
        place_notification(area(9.0, 9.0, w, h), window())
            .unwrap()
            .values()
    };
    assert_eq!(place(100.0, 50.0), [300.0, 250.0, 100.0, 50.0]);
    assert_eq!(place(500.0, 50.0), [0.0, 250.0, 400.0, 50.0]);
}
