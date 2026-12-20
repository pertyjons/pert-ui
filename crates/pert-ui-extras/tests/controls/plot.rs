//! Shared record projection through the optional public API.
use pert_ui::{DataSource, SortDirection};
use pert_ui_extras::plot::{PlotData, PlotError, PlotSeries, PlotSeriesId};

#[test]
fn one_projection_per_record_and_no_record_clones() -> Result<(), PlotError> {
    struct Sample(f64, f64, f64);
    let records = DataSource::new([Sample(1., 8., 3.), Sample(2., 2., 4.), Sample(3., 1., 5.)]);
    let filtered = records.filtered(|r| r.0 != 2.);
    let table = filtered.sorted_by(SortDirection::Ascending, |a, b| a.1.total_cmp(&b.1));
    let mut calls = 0;
    let id = PlotSeriesId::new();
    let a = PlotSeries::line_from(id.clone(), &filtered, |r| {
        calls += 1;
        (r.0, r.1)
    })?;
    let b = PlotSeries::line_from(PlotSeriesId::new(), &filtered, |r| (r.0, r.2))?;
    let other = DataSource::new([(1., 5.), (1.5, 2.)]);
    let c = PlotSeries::line_from(PlotSeriesId::new(), &other, |r| *r)?;
    let snapshot = PlotData::new([a, b, c])?;
    assert_eq!(snapshot, snapshot.clone());
    assert_ne!(snapshot, PlotData::new(snapshot.series().iter().cloned())?);
    assert_eq!(calls, 2);
    assert_eq!(snapshot.series()[0].runs()[0], [(1., 8.), (3., 1.)]);
    assert_eq!(snapshot.series()[1].runs()[0], [(1., 3.), (3., 5.)]);
    assert_eq!(snapshot.series()[2].runs()[0], [(1., 5.), (1.5, 2.)]);
    assert_eq!(
        PlotSeries::line_from(id.clone(), &table, |r| (r.0, r.1)).unwrap_err(),
        PlotError::Unordered(id, 1)
    );
    Ok(())
}

#[test]
fn reject_invalid_samples_and_preserve_explicit_gaps() -> Result<(), PlotError> {
    let id = PlotSeriesId::new();
    let empty = PlotSeries::line(id.clone(), [])?;
    assert!(empty.runs().is_empty());
    assert_eq!(
        PlotData::new([empty.clone(), empty]).unwrap_err(),
        PlotError::DuplicateSeries(id.clone(), 1)
    );
    assert_ne!(PlotData::new([])?, PlotData::new([])?);
    let segments = PlotSeries::line_runs(id.clone(), [[(1., 2.)], [(3., 2.)]])?;
    assert_eq!(segments.runs().len(), 2);
    assert_eq!(
        PlotSeries::line_runs(id.clone(), [vec![(0., 0.)], vec![]]).unwrap_err(),
        PlotError::EmptyRun(id.clone(), 1)
    );
    for x in [-1., 0.] {
        assert_eq!(
            PlotSeries::line_runs(id.clone(), [[(0., 2.)], [(x, 2.)]]).unwrap_err(),
            PlotError::Unordered(id.clone(), 1)
        );
    }
    for pair in [(f64::INFINITY, 0.), (0., f64::NAN), (f64::NEG_INFINITY, 1.)] {
        assert_eq!(
            PlotSeries::line(id.clone(), [pair]).unwrap_err(),
            PlotError::NonFinite(id.clone(), 0)
        );
    }
    Ok(())
}

#[test]
fn grouping_keeps_order_within_series_and_ids_across_group_reordering() -> Result<(), PlotError> {
    let ids = [PlotSeriesId::new(), PlotSeriesId::new()];
    let build = |rows: DataSource<(usize, f64)>| {
        let series = rows
            .grouped_by(|r| r.0)
            .into_iter()
            .map(|(key, group)| PlotSeries::line_from(ids[key].clone(), &group, |r| (r.1, 0.)))
            .collect::<Result<Vec<_>, _>>()?;
        PlotData::new(series)
    };
    let a = build(DataSource::new([(0, 1.), (1, 1.), (0, 2.)]))?;
    let b = build(DataSource::new([(1, 1.), (0, 1.), (0, 2.)]))?;
    assert_eq!(a.series()[0].id(), b.series()[1].id());
    assert_eq!(a.series()[0].runs(), b.series()[1].runs());
    assert!(build(DataSource::new([]))?.series().is_empty());
    Ok(())
}

#[test]
fn errors_identify_the_series_and_flat_sample_position() {
    let id = PlotSeriesId::default();
    assert_ne!(id, PlotSeriesId::default());
    let first = [(1., 1.), (2., 0.)];
    for (x, error) in [
        (f64::NAN, PlotError::NonFinite(id.clone(), 2)),
        (1., PlotError::Unordered(id.clone(), 2)),
    ] {
        let runs = [first, [(x, 2.), (4., 4.)]];
        assert_eq!(PlotSeries::line_runs(id.clone(), runs).unwrap_err(), error);
    }
}

#[test]
fn shared_navigation_rejects_bad_writes_and_preserves_offscreen_cursor()
-> Result<(), Box<dyn std::error::Error>> {
    use pert_ui_extras::plot::{PlotAxis, PlotLink};
    let ui = pert_ui::Runtime::new();
    let link = PlotLink::new(&ui, PlotAxis::log(1., 100.)?);
    let sibling = link.clone();
    let check = |error, expected| {
        let pert_ui::RuntimeError::Application(cause) = error else {
            panic!("expected plot error")
        };
        assert_eq!(cause.downcast_ref::<PlotError>(), Some(&expected));
    };
    check(
        link.set_cursor(Some(f64::NAN)).unwrap_err(),
        PlotError::InvalidCursor,
    );
    check(
        link.set_window(PlotAxis::linear(5., 40.)?).unwrap_err(),
        PlotError::InvalidWindow,
    );
    let bad = PlotSeries::line(PlotSeriesId::new(), [(0., 1.), (1., 1.)])?;
    assert!(bad.reduced_lines(link.limits().map(600.)?, 1., 0.).is_err());
    assert!(link.set_cursor(Some(1.))?);
    let view = PlotAxis::log(5., 40.)?;
    assert!(sibling.set_window(view)?);
    assert!(!link.set_window(view)?);
    assert!(link.set_window(PlotAxis::linear(5., 40.)?).is_err());
    assert!(link.set_window(PlotAxis::log(0.1, 100.)?).is_err());
    for x in [0., 101., f64::NAN] {
        assert!(link.set_cursor(Some(x)).is_err());
    }
    assert_eq!(sibling.cursor().get()?, Some(1.));
    assert_eq!(link.window().get()?, view);
    assert!(sibling.set_cursor(None)?);
    assert_eq!(link.cursor().get()?, None);
    Ok(())
}
