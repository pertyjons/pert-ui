use super::*;

#[test]
fn readout_abbreviates_without_merging_distinct_endpoints() {
    let zero = SliderRange::continuous(-1., 1., -0., 0.).unwrap();
    assert_eq!(zero.readout(), "0 – 0");
    let v = SliderRange::continuous(-1., 1., -0.4878048780487805, 0.5).unwrap();
    assert_eq!(v.readout(), "-0.4878 – 0.5");
    let close = SliderRange::continuous(0., 1., 0.5, 0.50000001).unwrap();
    assert_eq!(close.readout(), "0.5 – 0.50000001");
}

#[test]
fn band_translation_repairs_rounding_at_the_larger_endpoint() {
    let v = SliderRange::continuous(0., 1000., 0., 128.)
        .unwrap()
        .with_minimum_gap(128.)
        .unwrap();
    let moved = v.shifted(Part::Band, 0.2, None);
    assert_eq!(moved.start, 0.2);
    assert!(moved.end - moved.start >= 128.);
}

#[test]
fn a_moved_part_keeps_the_decimals_its_gesture_can_tell_apart() {
    let v = SliderRange::continuous(0., 1., 0.1, 0.7).unwrap();
    let pixel = 1. / 196.;
    let ends = |v: SliderRange| (v.start(), v.end());
    let start = Part::Handle(Endpoint::Start);
    let end = Part::Handle(Endpoint::End);
    let drag = |v: SliderRange, part, pixels: f64| {
        v.shifted(part, pixels * pixel, pointer_decimals(pixel))
    };
    assert_eq!(ends(drag(v, start, 13.)), (0.166, 0.7));
    assert_eq!(ends(drag(v, end, 13.)), (0.1, 0.766));
    // The band keeps its width, also against either end.
    assert_eq!(ends(drag(v, Part::Band, 13.)), (0.166, 0.766));
    assert_eq!(ends(drag(v, Part::Band, 1000.)), (0.4, 1.));
    assert_eq!(ends(drag(v, Part::Band, -1000.)), (0., 0.6));
    // Values of the application stay as they are until they are moved.
    let noisy = SliderRange::continuous(0., 1., 0.123_456_789, 0.7).unwrap();
    assert_eq!(drag(noisy, Part::Band, 0.), noisy);
    assert_eq!(ends(drag(noisy, end, 13.)), (0.123_456_789, 0.766));
    // Keys: ten steps of a hundredth are a tenth, there and back.
    let mut stepped = v;
    for _ in 0..10 {
        stepped = stepped.shifted(start, 0.01, step_decimals(0.01));
    }
    assert_eq!(ends(stepped), (0.2, 0.7));
    for _ in 0..10 {
        stepped = stepped.shifted(Part::Band, -0.01, step_decimals(0.01));
    }
    assert_eq!(ends(stepped), (0.1, 0.6));
    let odd = SliderRange::continuous(0., 125., 0., 125.).unwrap();
    let step = 125. / 100.;
    assert_eq!(odd.shifted(start, step, step_decimals(step)).start(), 1.25);
}

#[test]
fn a_part_reaches_its_limits_exactly_and_never_goes_the_other_way() {
    let start = Part::Handle(Endpoint::Start);
    let end = Part::Handle(Endpoint::End);
    let uneven = SliderRange::continuous(0.1236, 1.1236, 1.1236, 1.1236).unwrap();
    let step = uneven.span() / 100.;
    let home = uneven.shifted(start, -uneven.span(), step_decimals(step));
    assert_eq!(home.start(), 0.1236);
    let v = SliderRange::continuous(0., 1.0004, 0., 0.).unwrap();
    for decimals in [step_decimals(v.span() / 100.), pointer_decimals(0.005)] {
        assert_eq!(v.shifted(end, v.span(), decimals).end(), 1.0004);
    }
    let v = SliderRange::continuous(0., 1., 0.121, 0.7).unwrap();
    for part in [start, Part::Band] {
        assert_eq!(v.shifted(part, 0.002, Some(2)), v);
        assert_eq!(v.shifted(part, 0.01, Some(2)).start(), 0.13);
    }
    assert_eq!(v.shifted(end, -0.002, Some(2)), v);
}
