use super::*;
#[test]
fn snapping_is_independent_inclusive_and_stable() {
    let p = Point::from_i16;
    let guides = SnapGuides::nearest(p(5, 6), [p(3, 10), p(7, 11)], Length::from(2));
    assert_eq!(guides.apply(p(5, 6)), p(3, 6));
    assert_eq!(guides.y(), None);
    assert_eq!(
        SnapGuides::nearest(p(1, 1), [], Length::from(4)),
        SnapGuides::default()
    );
}

#[test]
fn bounded_resize_clamps_before_validating_the_result() {
    let bounds = Rect::new(0., 0., f32::MAX, 10.).unwrap();
    let delta = Point::new(f32::MAX, 0.).unwrap();
    let fixed = SizeLimits::exact(Size::from([40, 40]));
    assert_eq!(
        ResizeHandle::Right
            .resize(bounds, delta, fixed)
            .unwrap()
            .width(),
        40.
    );
    assert!(
        ResizeHandle::Right
            .resize(bounds, delta, SizeLimits::at_least(Size::ZERO))
            .is_err()
    );
}

#[test]
fn each_handle_picks_and_resizes_from_the_original() {
    let r = Rect::new(1., 2., 50., 20.).unwrap();
    let limits = SizeLimits::at_least(Size::from([5, 5]));
    assert_eq!(
        ResizeHandle::pick(r, Point::from_i16(26, 12), Length::from(2)),
        Ok(None)
    );
    assert_eq!(
        ResizeHandle::pick(r, Point::from_i16(26, 4), Length::from(2)),
        Ok(Some(ResizeHandle::Top))
    );
    let fixed = SizeLimits::exact(Size::from([40, 40]));
    assert_eq!(
        ResizeHandle::Left
            .resize(r, Point::ZERO, fixed)
            .unwrap()
            .values(),
        [11., 2., 40., 20.]
    );
    for h in ResizeHandle::ALL {
        let at = h.position(r).unwrap();
        assert_eq!(ResizeHandle::pick(r, at, Length::from(3)), Ok(Some(h)));
        let moved = h.resize(r, Point::from_i16(4, 3), limits).unwrap();
        let (x, y) = h.direction();
        assert_eq!(
            h.position(moved),
            at.offset(if x == 0. { 0. } else { 4. }, if y == 0. { 0. } else { 3. })
        );
    }
    let tiny = ResizeHandle::TopLeft
        .resize(r, Point::from_i16(100, 100), limits)
        .unwrap();
    assert_eq!(tiny.values(), [46., 17., 5., 5.]);
    assert_eq!(
        ResizeHandle::pick(Rect::from_size(Size::ZERO), Point::ZERO, Length::from(1)),
        Ok(Some(ResizeHandle::TopLeft))
    );
}

#[test]
fn edge_steps_ramp_on_both_axes_and_stop_in_the_middle() {
    let p = Point::from_i16;
    let s = Size::from([100, 30]);
    assert_eq!(EdgeScroll::at(p(50, 15), s), None);
    assert_eq!(EdgeScroll::at(p(12, 40), s).unwrap().delta(), p(-6, 12));
    assert_eq!(EdgeScroll::at(p(-5, 5), s).unwrap().delta(), p(-12, -6));
    assert_eq!(EdgeScroll::at(p(1, 1), Size::ZERO), None);
}
