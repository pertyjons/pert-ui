use super::*;

#[test]
fn supplied_steps_are_validated_and_selected_in_pixels() {
    let steps = [3840., 240., 960., 240.];
    let start = 960. * 1_000_000_000.;
    let axis = AxisMapping::new(start, 10. / 240.).unwrap();
    assert_eq!(axis.tick_step_from(10., &steps), Some(240.));
    assert_eq!(axis.tick_step_from(11., &steps), Some(960.));
    assert_eq!(axis.tick_step_from(41., &steps), Some(3840.));
    assert_eq!(axis.tick_step_from(161., &steps), None);
    assert_eq!(
        axis.ticks_from(20., 10., &steps).collect::<Vec<_>>(),
        [start, start + 240., start + 480.]
    );
    for bad in [0., -1., f64::NAN, f64::INFINITY] {
        assert_eq!(axis.tick_step_from(10., &[240., bad]), None);
    }
    assert_eq!(axis.ticks_from(1e12, 10., &steps).count(), MAX_TICKS);
}
#[test]
fn rejects_invalid_mappings() {
    assert_eq!(
        AxisMapping::new(f64::NAN, 1.0),
        Err(GeometryError::NonFinite)
    );
    assert_eq!(
        AxisMapping::new(0.0, f64::INFINITY),
        Err(GeometryError::NonFinite)
    );
    assert_eq!(
        AxisMapping::new(0.0, 0.0),
        Err(GeometryError::NonPositiveScale)
    );
    assert_eq!(
        AxisMapping::new(0.0, -2.0),
        Err(GeometryError::NonPositiveScale)
    );
    assert_eq!(
        AxisMapping::new(0.0, f64::MIN_POSITIVE / 2.0),
        Err(GeometryError::NonPositiveScale)
    );
}

#[test]
fn keeps_precision_far_from_zero() {
    let samples = AxisMapping::new(3_000_000_000.0, 0.5).unwrap();
    assert_eq!(samples.pixel(3_000_000_001.0), 0.5);
    let zoomed = samples.zoomed_at(4.0, 200.0).unwrap();
    assert_eq!(zoomed.value(200.0), samples.value(200.0));
}

#[test]
fn panning_moves_content_toward_higher_pixels() {
    let time = AxisMapping::new(10.0, 20.0).unwrap();
    let panned = time.panned(40.0).unwrap();
    assert_eq!(panned.pixel(10.0), 40.0);
}

#[test]
fn tick_steps_are_one_two_or_five() {
    let axis = AxisMapping::new(0.0, 100.0).unwrap();
    assert_eq!(axis.tick_step(40.0), Some(0.5));
    assert_eq!(axis.tick_step(100.0), Some(1.0));
    assert_eq!(axis.tick_step(150.0), Some(2.0));
    assert_eq!(axis.tick_step(0.0), None);
    assert_eq!(axis.tick_step(f64::NAN), None);
    let marks: Vec<f64> = AxisMapping::new(-0.3, 100.0)
        .unwrap()
        .ticks(250.0, 100.0)
        .collect();
    assert_eq!(marks, [0.0, 1.0, 2.0]);
    assert_eq!(axis.ticks(f64::NAN, 10.0).count(), 0);
    assert_eq!(axis.ticks(1e12, 1e-9).count(), MAX_TICKS);
}

#[test]
fn ticks_stay_finite_increasing_and_visible() {
    // Far from zero, one-unit marks are no longer distinguishable.
    let far = AxisMapping::new(1e20, 1.0).unwrap();
    let marks: Vec<f64> = far.ticks(1.0, 1.0).collect();
    assert!(marks.len() <= 1, "{}", marks.len());
    // An index that overflows yields nothing rather than infinities.
    let huge = AxisMapping::new(-1e308, 1e10).unwrap();
    assert!(huge.ticks(100.0, 1.0).all(f64::is_finite));
    let axis = AxisMapping::new(-3.7, 10.0).unwrap();
    let marks: Vec<f64> = axis.ticks(100.0, 20.0).collect();
    assert!(marks.windows(2).all(|pair| pair[0] < pair[1]));
    let (start, end) = axis.visible(100.0);
    assert!(marks.iter().all(|mark| (start..=end).contains(mark)));
}

#[test]
fn zooming_to_the_same_scale_changes_nothing() {
    let tiny = AxisMapping::new(1.0, 1e-16).unwrap();
    assert_eq!(tiny.zoomed_at(1e-16, 1.0), Ok(tiny));
    let fine = AxisMapping::new(0.0, 1e-307).unwrap();
    assert_eq!(fine.zoomed_at(1e-307, 1000.0), Ok(fine));
    assert!(
        fine.zoomed_at(2e-307, 1.0).is_ok(),
        "no infinity minus infinity"
    );
    assert_eq!(fine.zoomed_at(1.0, f64::NAN), Err(GeometryError::NonFinite));
}
