use super::*;
#[test]
fn rejects_invalid_domains_and_scales() {
    for (a, b) in [
        (0., 1.),
        (-1., 10.),
        (1., 1.),
        (2., 1.),
        (1., f64::INFINITY),
        (f64::NAN, 1.),
    ] {
        assert!(PlotAxis::new(PlotScale::Log, a, b).is_err());
    }
    assert!(PlotAxis::new(PlotScale::Linear, -f64::MAX, f64::MAX).is_err());
    let log = PlotAxis::new(PlotScale::Log, 1., 10.).unwrap();
    assert!(log.map(0.).is_err());
    let axis = log.map(200.).unwrap();
    for x in [0., -1., f64::INFINITY, f64::NAN] {
        assert!(axis.pixel(x).is_err());
    }
    assert!(axis.value(f64::INFINITY).is_err());
}

#[test]
fn edges_extrapolation_and_linear_ticks() -> Result<(), GeometryError> {
    let log = PlotAxis::new(PlotScale::Log, 1., 10.)?.map(300.)?;
    assert!(log.pixel(0.5)? < 0.);
    assert!((log.value(log.pixel(0.5)?)? - 0.5).abs() < 1e-14);
    assert!(log.value(-1e6).is_err());
    for gap in [0., -1., f64::NAN] {
        assert!(log.ticks(gap).is_err());
    }
    let wide = PlotAxis::new(PlotScale::Log, 1e-300, 1e300)?
        .map(60000.)?
        .ticks(60.)?;
    assert_eq!(wide.first(), Some(&1e-300));
    assert_eq!(wide.last(), Some(&1e300));
    let axis = PlotAxis::new(PlotScale::Linear, -10., 10.)?.map(200.)?;
    assert_eq!(axis.ticks(50.)?, [-10., -5., 0., 5., 10.]);
    Ok(())
}

#[test]
fn narrow_large_origins_and_wide_ratios_round_trip() -> Result<(), GeometryError> {
    for scale in [PlotScale::Linear, PlotScale::Log] {
        let low = 1e15;
        let axis = PlotAxis::new(scale, low, low + 4.)?.map(800.)?;
        for i in 0..=32 {
            let x = low + f64::from(i) / 8.;
            assert_eq!(axis.value(axis.pixel(x)?)?, x);
        }
    }
    let wide = PlotAxis::new(PlotScale::Log, 1e-300, 1e300)?.map(600.)?;
    for x in [1e-300, 1e-160, 1., 1e150, 1e300] {
        assert!((wide.value(wide.pixel(x)?)? / x - 1.).abs() < 1e-12);
    }
    Ok(())
}

#[test]
fn log_ticks_use_decades_minors_and_local_linear_steps() -> Result<(), GeometryError> {
    let log = PlotAxis::new(PlotScale::Log, 1., 100.)?;
    assert_eq!(
        log.map(800.)?.ticks(60.)?,
        [1., 2., 5., 10., 20., 50., 100.]
    );
    assert_eq!(log.map(200.)?.ticks(60.)?, [1., 10., 100.]);
    for (a, b) in [(1e-300, 1e300), (101., 102.)] {
        let axis = PlotAxis::new(PlotScale::Log, a, b)?.map(640.)?;
        let ticks = axis.ticks(60.)?;
        assert!(ticks.len() >= 4 && ticks.len() <= 11);
        for pair in ticks.windows(2) {
            assert!(axis.pixel(pair[1])? - axis.pixel(pair[0])? >= 60. - 1e-10);
        }
    }
    Ok(())
}

#[test]
fn pan_zoom_and_resize_keep_the_domain() -> Result<(), GeometryError> {
    for scale in [PlotScale::Linear, PlotScale::Log] {
        let limits = PlotAxis::new(scale, 1., 1000.)?;
        let full = limits.map(720.)?;
        let zoom = full.navigate(limits, 0., 4., 180.)?;
        let anchor = full.value(180.)?;
        assert!((zoom.map(360.)?.pixel(anchor)? - 90.).abs() < 1e-9);
        let right = zoom.map(720.)?.navigate(limits, 1e6, 1., 0.)?;
        assert_eq!(right.high, 1000.);
        let left = right.map(720.)?.navigate(limits, -1e6, 1., 0.)?;
        assert_eq!(left.low, 1.);
        assert_eq!(left.map(720.)?.navigate(limits, 0., 0.1, 100.)?, limits);
        assert!(full.navigate(limits, 0., 0., 0.).is_err());
        assert!(full.navigate(limits, f64::NAN, 1., 0.).is_err());
    }
    let adjacent = PlotAxis::new(PlotScale::Linear, 1e16, 1e16 + 2.)?;
    assert_eq!(
        adjacent.map(640.)?.navigate(adjacent, 0., 5., 0.)?,
        adjacent
    );
    Ok(())
}
