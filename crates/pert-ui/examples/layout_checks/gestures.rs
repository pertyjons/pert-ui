//! Drags, hover and scrolling that leave nothing held behind.
use crate::{Checked, fixture::*, placement::*};
use pert_ui::{CursorIcon, ProfileOperation, prelude::*, testing::*};

/// Ends a gesture in the selected window without completing it, as a dropped
/// `PointerDrag` does, for a button held across steps of its own. The
/// cancellation also drops held keys. The release that follows is outside the
/// window, so no control takes it for a click; it ends the press that closed a
/// menu, which the runtime otherwise pairs with the next release. It is for a
/// check that has already failed, whose error is the one to report, so
/// further errors are ignored.
pub fn abandon(ui: &mut Runtime, at: Point) {
    let release = PointerKind::Release(PointerButton::Primary);
    let _ = ui.cancel_input();
    let _ = ui.pointer_input(PointerEvent::new(at, release).outside());
}

/// A point at `fraction` of the component's width, halfway down.
pub fn across(component: &ComponentInspection, fraction: f32) -> Checked<Point> {
    let [x, y, width, height] = component
        .details
        .box_model
        .border_box
        .ok_or("not laid out")?;
    Ok(Point::new(x + width * fraction, y + height / 2.0)?)
}

fn scrolled(ui: &Runtime) -> Checked<f64> {
    match component(ui, FORM)?.details.properties.get("scroll_y") {
        Some(InspectValue::Number(offset)) => Ok(*offset),
        other => Err(format!("the form reports scroll_y as {other:?}").into()),
    }
}

pub fn check() -> Checked {
    let mut fixture = Fixture::new(Cover::None)?;
    let slider = component(&fixture.ui, LEVEL)?;
    let (start, _) = fixture.level()?;
    let preview = fixture.level.snapshot();
    let outside = Point::new(600.0, 380.0)?;

    // Cancelled outside the control: nothing was committed.
    let mut driver = Driver::new(&mut fixture.ui);
    let mut drag = driver.begin_drag(across(&slider, 0.5)?)?;
    drag.move_to(across(&slider, 0.9)?)?;
    drag.move_to(outside)?;
    assert!(preview.get()?.preview.is_some_and(|value| value > start));
    drag.cancel()?;
    assert_eq!(fixture.level()?, (start, None));

    // Abandoned in the middle, as by a check that failed.
    let mut driver = Driver::new(&mut fixture.ui);
    let mut drag = driver.begin_drag(across(&slider, 0.5)?)?;
    drag.move_to(across(&slider, 0.9)?)?;
    assert!(preview.get()?.preview.is_some_and(|value| value > start));
    drop(drag);
    assert_eq!(fixture.level()?, (start, None));

    // Later movement edits nothing, and a fresh drag works.
    for fraction in [0.1, 0.9] {
        let at = across(&slider, fraction)?;
        Driver::new(&mut fixture.ui).pointer(at, PointerKind::Move)?;
        assert_eq!(fixture.level()?, (start, None));
    }
    let gain = component(&fixture.ui, GAIN)?;
    assert!(press_at(&mut fixture.ui, middle(&gain)?)?.reached(&gain));
    let mut driver = Driver::new(&mut fixture.ui);
    let mut drag = driver.begin_drag(across(&slider, 0.5)?)?;
    drag.move_to(across(&slider, 0.8)?)?;
    drag.release()?;
    let (moved, preview) = fixture.level()?;
    assert!(moved > start && preview.is_none());

    // Abandoning a gesture clicks nothing, whatever the pointer is over.
    let at = middle(&gain)?;
    deliver(
        &mut fixture.ui,
        at,
        PointerKind::Press(PointerButton::Primary),
    )?;
    let released = observe(&mut fixture.ui, ProfileOperation::PointerButton, |ui| {
        abandon(ui, at);
        Ok(())
    })?;
    assert!(released.is_empty());

    // A finished drag leaves a key the caller holds alone.
    fixture.ui.key_input(KeyCode::ShiftLeft, KeyAction::Press)?;
    Driver::new(&mut fixture.ui)
        .begin_drag(middle(&gain)?)?
        .release()?;
    assert_eq!(fixture.ui.keyboard().pressed().count(), 1);
    fixture
        .ui
        .key_input(KeyCode::ShiftLeft, KeyAction::Release)?;

    // Hover follows the pointer and ends when it leaves the window.
    let ui = &mut fixture.ui;
    let at = middle(&gain)?;
    Driver::new(ui).pointer(at, PointerKind::Move)?;
    assert_eq!(ui.cursor_icon(), CursorIcon::Text);
    ui.pointer_input(PointerEvent::new(at, PointerKind::Leave).outside())?;
    assert_eq!(ui.cursor_icon(), CursorIcon::Default);

    // The wheel scrolls the form only while the pointer is over it.
    let rest = scrolled(ui)?;
    let wheel = PointerKind::Scroll(Point::new(0.0, 40.0)?);
    Driver::new(ui).pointer(outside, wheel)?;
    assert_eq!(scrolled(ui)?, rest);
    let form = middle(&component(ui, FORM)?)?;
    Driver::new(ui).pointer(form, wheel)?;
    assert_ne!(scrolled(ui)?, rest);
    assert_eq!(fixture.level()?, (moved, None));
    Ok(())
}
