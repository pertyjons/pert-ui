use pert_ui::testing::Driver;
use pert_ui::*;
use pert_ui_extras::*;
use std::num::NonZeroU32;
use std::time::Duration;

fn prices(a: i32, b: i32) -> SliderRange {
    SliderRange::stepped(0, 100, a, b, NonZeroU32::MIN).unwrap()
}
fn setup(range: SliderRange) -> (Runtime, Signal<SliderRange>, Signal<bool>, WidgetId) {
    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(216., 50., 1.).unwrap())
        .unwrap();
    let value = ui.signal(range);
    let enabled = ui.signal(true);
    let slider = RangeSlider::new(&ui, value.clone(), "Prices")
        .unwrap()
        .enabled(&enabled);
    let root = ui.mount_tree(slider.key("prices")).unwrap();
    ui.flush(Duration::ZERO).unwrap();
    (ui, value, enabled, root)
}
fn at(x: f32) -> Point {
    Point::new(x, 24.).unwrap()
}

#[test]
fn values_validate_both_endpoints_and_gap() {
    let step = NonZeroU32::new(5).unwrap();
    assert!(SliderRange::continuous(0., 1., 0.4, f64::NAN).is_err());
    assert!(SliderRange::continuous(0., 1., 0.8, 0.2).is_err());
    assert!(SliderRange::stepped(0, 99, 10, 30, step).is_err());
    assert!(SliderRange::stepped(0, 100, 11, 30, step).is_err());
    let range = SliderRange::stepped(0, 100, 10, 30, step).unwrap();
    assert!(range.with_minimum_gap(21.).is_err());
    assert!(range.with_minimum_gap(12.).is_err());
    assert!(range.with_minimum_gap(f64::NAN).is_err());
}

#[test]
fn band_commits_once_and_never_resurrects_a_cancelled_edit() {
    let (mut ui, value, enabled, _) = setup(prices(20, 60));
    let mut driver = Driver::new(&mut ui);
    let before = value.revision();
    let mut drag = driver.begin_drag(at(88.)).unwrap();
    drag.move_to(at(200.)).unwrap();
    assert_eq!(value.get().unwrap(), prices(20, 60));
    drag.cancel().unwrap();
    assert_eq!(value.revision(), before);
    driver.drag(at(88.), at(200.)).unwrap();
    assert_eq!(value.get().unwrap(), prices(60, 100));
    assert_eq!(value.revision(), before + 1);
    let mut drag = driver.begin_drag(at(128.)).unwrap();
    drag.move_to(at(80.)).unwrap();
    value.set(prices(60, 90)).unwrap();
    drag.release().unwrap();
    assert_eq!(value.get().unwrap(), prices(60, 90));
    let mut drag = driver.begin_drag(at(128.)).unwrap();
    drag.move_to(at(80.)).unwrap();
    enabled.set(false).unwrap();
    drag.release().unwrap();
    assert_eq!(value.get().unwrap(), prices(60, 90));
}

#[test]
fn coincident_handles_are_reachable_and_keyboard_obeys_the_gap() {
    let (mut ui, value, _, root) = setup(prices(0, 0));
    ui.focus(&root).unwrap();
    let mut driver = Driver::new(&mut ui);
    driver.drag(at(10.), at(30.)).unwrap();
    assert_eq!(value.get().unwrap(), prices(0, 10));
    value.set(prices(100, 100)).unwrap();
    driver.settle().unwrap();
    driver.drag(at(205.), at(185.)).unwrap();
    assert_eq!(value.get().unwrap(), prices(90, 100));
    let limited = prices(20, 60).with_minimum_gap(5.).unwrap();
    value.set(limited).unwrap();
    driver.settle().unwrap();
    driver.key(KeyCode::End).unwrap();
    assert_eq!(value.get().unwrap().start(), 55.);
    driver.key(KeyCode::Space).unwrap();
    driver.key(KeyCode::ArrowRight).unwrap();
    assert_eq!(value.get().unwrap().end(), 61.);
}

#[test]
fn continuous_drag_preserves_the_grab_offset_and_cancel_on_capture_loss() {
    let initial = SliderRange::continuous(-1., 1., -0.5, 0.5).unwrap();
    let (mut ui, value, _, _) = setup(initial);
    let mut driver = Driver::new(&mut ui);
    let mut drag = driver.begin_drag(at(60.)).unwrap();
    drag.move_to(at(110.)).unwrap();
    drop(drag);
    driver.settle().unwrap();
    assert_eq!(value.get().unwrap(), initial);
    driver.drag(at(60.), at(110.)).unwrap();
    assert_eq!(value.get().unwrap().start(), 0.);
}

#[test]
fn continuous_endpoint_can_reach_a_fractional_gap() {
    let initial = SliderRange::continuous(0., 1., 0., 1.)
        .unwrap()
        .with_minimum_gap(0.1)
        .unwrap();
    let (mut ui, value, _, root) = setup(initial);
    ui.focus(&root).unwrap();
    Driver::new(&mut ui).key(KeyCode::End).unwrap();
    let v = value.get().unwrap();
    assert!(v.end() - v.start() >= 0.1);
    assert!((v.start() - 0.9).abs() < 1e-12);
}

#[test]
fn same_frame_steps_observe_each_other_and_endpoints_do_not_write() {
    let (mut ui, value, _, root) = setup(prices(20, 60));
    ui.focus(&root).unwrap();
    ui.flush(Duration::ZERO).unwrap();
    for key in [
        KeyCode::ArrowRight,
        KeyCode::ArrowRight,
        KeyCode::Space,
        KeyCode::End,
    ] {
        ui.key_input(key, KeyAction::Press).unwrap();
        ui.key_input(key, KeyAction::Release).unwrap();
    }
    assert_eq!(value.get().unwrap(), prices(22, 100));
    let before = value.revision();
    ui.key_input(KeyCode::ArrowRight, KeyAction::Press).unwrap();
    assert_eq!(value.revision(), before);
    assert!(
        SliderRange::continuous(0., 1., 0., 0.7)
            .unwrap()
            .with_minimum_gap(0.7)
            .is_ok()
    );
    assert!(SliderRange::continuous(-f64::MAX, f64::MAX, 0., 0.).is_err());
}

#[test]
fn keyboard_writes_repaint_the_selected_band() {
    let (mut ui, _, _, root) = setup(prices(20, 60));
    ui.focus(&root).unwrap();
    ui.flush(Duration::ZERO).unwrap();
    let band = |ui: &mut Runtime| {
        ui.paint()
            .unwrap()
            .commands()
            .iter()
            .filter_map(|c| match c {
                DrawCommand::FillRect { rect, .. } if rect.height() == 4. => Some(rect.width()),
                _ => None,
            })
            .next_back()
            .unwrap()
    };
    let before = band(&mut ui);
    Driver::new(&mut ui).key(KeyCode::ArrowRight).unwrap();
    assert!(band(&mut ui) < before);
}
