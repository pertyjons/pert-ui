use super::*;
use crate::{Component, Element, Signal};
use std::{cell::Cell, rc::Rc};

#[test]
fn reversal_idle_and_reduced_motion() -> Result<(), RuntimeError> {
    struct Glow(Transition, Signal<f32>, Rc<Cell<f32>>);
    impl Component for Glow {
        fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
            let target = cx.read_paint(&self.1)?;
            self.2.set(self.0.update(cx, target)?);
            Ok(())
        }
    }
    let mut ui = crate::text::fonts::test_runtime();
    ui.set_viewport(crate::Viewport::new(100., 100., 1.)?)?;
    let target = ui.signal(0.);
    let value = Rc::new(Cell::new(0.));
    let id = ui.mount_tree(Element::new(
        "glow",
        Glow(
            Transition::new(0., Duration::from_secs(1))?,
            target.clone(),
            value.clone(),
        ),
    ))?;
    ui.flush(Duration::ZERO)?;
    ui.flush(Duration::from_secs(10))?;
    target.set(1.)?;
    ui.flush(Duration::from_secs(10))?;
    assert!(ui.next_deadline().is_some());
    ui.flush(Duration::from_millis(10500))?;
    assert_eq!(value.get(), 0.5);
    target.set(0.)?;
    ui.flush(Duration::from_millis(10500))?;
    assert_eq!(value.get(), 0.5);
    ui.flush(Duration::from_millis(11000))?;
    assert_eq!(value.get(), 0.25);
    ui.flush(Duration::from_millis(11500))?;
    assert_eq!(value.get(), 0.);
    assert_eq!(ui.next_deadline(), None);
    target.set(1.)?;
    ui.flush(ui.now())?;
    ui.set_visible(&id, false)?;
    ui.flush(Duration::from_secs(14))?;
    assert_eq!(ui.next_deadline(), None);
    ui.set_visible(&id, true)?;
    ui.flush(ui.now())?;
    assert_eq!(value.get(), 1.);
    target.set(0.)?;
    ui.ui_settings().set_motion(MotionPreference::Reduced)?;
    ui.flush(ui.now())?;
    assert_eq!(value.get(), 0.);
    assert_eq!(ui.next_deadline(), None);
    Ok(())
}

#[test]
fn eased_segments_use_time_since_target_change() {
    for (curve, expected) in [(Easing::EaseIn, 0.0625), (Easing::EaseInOut, 0.15625)] {
        let mut segment = Transition::new(0., Duration::from_secs(4))
            .unwrap()
            .easing(curve);
        segment.set_target(Duration::from_secs(2), 1.).unwrap();
        assert_eq!(segment.value_at(Duration::ZERO), 0.);
        assert_eq!(segment.value_at(Duration::from_secs(3)), expected);
    }
}

#[test]
fn immediate_and_invalid_targets() {
    assert_eq!(
        Transition::new(f32::NAN, Duration::ZERO),
        Err(GeometryError::NonFinite)
    );
    let mut x = Transition::new(1., Duration::ZERO).unwrap();
    x.set_target(Duration::ZERO, -1.).unwrap();
    assert_eq!(
        x.set_target(Duration::ZERO, f32::NAN),
        Err(GeometryError::NonFinite)
    );
    assert_eq!(x.value_at(Duration::ZERO), -1.);
    assert!(!x.is_active(Duration::ZERO));
}
