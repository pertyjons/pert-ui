//! Drags, hover and scrolling that leave nothing held behind.
use crate::{Checked, fixture::*, placement::*};
use pert_ui::{CursorIcon, ProfileOperation, prelude::*, testing::*};

/// A drag with the primary button. Dropping it before the button is released,
/// as an early return from a failed check does, cancels the input.
pub struct Drag<'a> {
    ui: &'a mut Runtime,
    at: Point,
    held: bool,
}
impl<'a> Drag<'a> {
    pub fn start(ui: &'a mut Runtime, at: Point) -> Checked<Self> {
        // Held before the press: one that fails can still have been admitted.
        let held = true;
        let mut drag = Self { ui, at, held };
        drag.send(PointerKind::Press(PointerButton::Primary))?;
        Ok(drag)
    }
    fn send(&mut self, kind: PointerKind) -> Checked {
        self.ui.pointer_input(PointerEvent::new(self.at, kind))?;
        Ok(())
    }
    pub fn to(&mut self, at: Point) -> Checked {
        self.at = at;
        self.send(PointerKind::Move)
    }
    /// Releases the button where the pointer is, which ends the drag as the
    /// control decides.
    pub fn release(mut self) -> Checked {
        // The runtime forgets the button even when a callback fails, so the
        // release is never sent twice.
        self.held = false;
        self.send(PointerKind::Release(PointerButton::Primary))
    }
    /// Cancels with Escape, then releases the button.
    pub fn cancel(self) -> Checked {
        self.ui.key_input(KeyCode::Escape, KeyAction::Press)?;
        self.ui.key_input(KeyCode::Escape, KeyAction::Release)?;
        self.release()
    }
}
impl Drop for Drag<'_> {
    fn drop(&mut self) {
        if self.held {
            abandon(self.ui, self.at);
        }
    }
}

/// Ends a gesture in the selected window without completing it. The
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
    let mut drag = Drag::start(&mut fixture.ui, across(&slider, 0.5)?)?;
    drag.to(across(&slider, 0.9)?)?;
    drag.to(outside)?;
    assert!(preview.get()?.preview.is_some_and(|value| value > start));
    drag.cancel()?;
    assert_eq!(fixture.level()?, (start, None));

    // Abandoned in the middle, as by a check that failed.
    let mut drag = Drag::start(&mut fixture.ui, across(&slider, 0.5)?)?;
    drag.to(across(&slider, 0.9)?)?;
    assert!(preview.get()?.preview.is_some_and(|value| value > start));
    drop(drag);
    assert_eq!(fixture.level()?, (start, None));

    // Later movement edits nothing, and a fresh drag works.
    for fraction in [0.1, 0.9] {
        let at = across(&slider, fraction)?;
        fixture
            .ui
            .pointer_input(PointerEvent::new(at, PointerKind::Move))?;
        assert_eq!(fixture.level()?, (start, None));
    }
    let gain = component(&fixture.ui, GAIN)?;
    assert!(press_at(&mut fixture.ui, middle(&gain)?)?.reached(&gain));
    let mut drag = Drag::start(&mut fixture.ui, across(&slider, 0.5)?)?;
    drag.to(across(&slider, 0.8)?)?;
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
    Drag::start(&mut fixture.ui, middle(&gain)?)?.release()?;
    assert_eq!(fixture.ui.keyboard().pressed().count(), 1);
    fixture
        .ui
        .key_input(KeyCode::ShiftLeft, KeyAction::Release)?;

    // Hover follows the pointer and ends when it leaves the window.
    let ui = &mut fixture.ui;
    let at = middle(&gain)?;
    ui.pointer_input(PointerEvent::new(at, PointerKind::Move))?;
    assert_eq!(ui.cursor_icon(), CursorIcon::Text);
    ui.pointer_input(PointerEvent::new(at, PointerKind::Leave).outside())?;
    assert_eq!(ui.cursor_icon(), CursorIcon::Default);

    // The wheel scrolls the form only while the pointer is over it.
    let rest = scrolled(ui)?;
    let wheel = PointerKind::Scroll(Point::new(0.0, 40.0)?);
    ui.pointer_input(PointerEvent::new(outside, wheel))?;
    Driver::new(ui).settle()?;
    assert_eq!(scrolled(ui)?, rest);
    ui.pointer_input(PointerEvent::new(middle(&component(ui, FORM)?)?, wheel))?;
    Driver::new(ui).settle()?;
    assert_ne!(scrolled(ui)?, rest);
    assert_eq!(fixture.level()?, (moved, None));
    Ok(())
}
