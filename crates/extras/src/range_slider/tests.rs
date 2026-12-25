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
    let moved = v.shifted(Part::Band, 0.2);
    assert_eq!(moved.start, 0.2);
    assert!(moved.end - moved.start >= 128.);
}
