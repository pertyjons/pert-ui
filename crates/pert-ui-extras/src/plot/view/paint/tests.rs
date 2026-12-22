use super::*;
#[test]
fn clipped_runs_resume_at_the_reentry_edge() -> Result<(), Box<dyn std::error::Error>> {
    let map = PlotAxis::linear(0., 100.)?.map(100.)?;
    let axes = Axes {
        area: Rect::new(0., 0., 100., 100.)?,
        x: map,
        y: map,
    };
    let line = PlotSeries::line(
        PlotSeriesId::new(),
        [(10., 50.), (30., 164.), (60., 164.), (80., 50.), (90., 40.)],
    )?;
    assert_eq!(line.style.reach(1.), 7.);
    let marks = axes.line(&line, 1.)?;
    let [Mark::Line(first), Mark::Line(last)] = marks.as_slice() else {
        panic!("outside samples must split the visible path");
    };
    assert_eq!(
        first.elements(),
        &[
            PathElement::Move(Point::new(10., 50.)?),
            PathElement::Line(Point::new(20., -7.)?)
        ]
    );
    assert_eq!(
        last.elements(),
        &[
            PathElement::Move(Point::new(70., -7.)?),
            PathElement::Line(Point::new(80., 50.)?),
            PathElement::Line(Point::new(90., 60.)?)
        ]
    );
    Ok(())
}

#[test]
fn singleton_band_keeps_both_edges_and_skips_offscreen_runs()
-> Result<(), Box<dyn std::error::Error>> {
    let map = PlotAxis::linear(0., 100.)?.map(100.)?;
    let axes = Axes {
        area: Rect::new(0., 0., 100., 100.)?,
        x: map,
        y: map,
    };
    let band = PlotSeries::band(
        PlotSeriesId::new(),
        [[(-10., 10., 20.)], [(50., 20., 90.)], [(110., 30., 70.)]],
    )?;
    let marks = axes.marks(&band, 1.)?;
    let [Mark::Line(path)] = marks.as_slice() else {
        panic!("expected a single visible band interval");
    };
    assert_eq!(
        path.elements(),
        &[
            PathElement::Move(Point::new(50., 80.)?),
            PathElement::Line(Point::new(50., 10.)?)
        ]
    );
    Ok(())
}

#[test]
fn cursor_uses_original_data_and_transformed_interpolation()
-> Result<(), Box<dyn std::error::Error>> {
    let id = PlotSeriesId::new;
    let axis = PlotAxis::log(1., 100.)?.map(600.)?;
    let axes = Axes {
        x: axis,
        y: axis,
        area: Rect::new(0., 0., 600., 600.)?,
    };
    let line = PlotSeries::line(id(), [(1., 1.), (100., 100.)])?;
    assert_eq!(axes.reading(&line, 10.)?, "≈10.000");
    let gap = PlotSeries::line_runs(id(), [[(1., 1.)], [(100., 100.)]])?;
    assert_eq!(axes.reading(&gap, 10.)?, "—");
    let points = PlotSeries::points(id(), [(1., 1.), (100., 100.)])?;
    assert_eq!(axes.reading(&points, 10.)?, "—");
    let bars = PlotSeries::bars(id(), 1., [(1., 5., 3.), (5., 10., 4.)])?;
    assert_eq!(axes.reading(&bars, 5.)?, "4");
    assert_eq!(axes.reading(&bars, 10.)?, "—");
    let band = PlotSeries::band(id(), [[(1., 1., 4.), (100., 25., 100.)]])?;
    assert_eq!(axes.reading(&band, 10.)?, "≈5.000–20.000");
    assert_eq!(axes.reading(&PlotSeries::horizontal(id(), 7.)?, 10.)?, "7");
    assert_eq!(axes.reading(&PlotSeries::vertical(id(), 7.)?, 10.)?, "—");
    Ok(())
}
#[test]
fn split_lobes_and_keep_both_band_extrema() -> Result<(), Box<dyn std::error::Error>> {
    let axis = PlotAxis::linear(0., 10.)?.map(100.)?;
    let axes = Axes {
        x: axis,
        y: axis,
        area: Rect::new(0., 0., 100., 100.)?,
    };
    let isolated = PlotSeries::area(PlotSeriesId::new(), 5., [[(5., 5.)]])?;
    assert!(matches!(
        axes.marks(&isolated, 1.)?.as_slice(),
        [Mark::Dot(_)]
    ));
    let area = PlotSeries::area(
        PlotSeriesId::new(),
        5.,
        [[(1., 1.), (1.01, 8.), (1.02, 1.)]],
    )?;
    assert_eq!(axes.marks(&area, 1.)?.len(), 3);
    let band = PlotSeries::band(
        PlotSeriesId::new(),
        [[
            (1., 2., 8.),
            (1.01, 0., 8.),
            (1.02, 2., 10.),
            (1.03, 2., 8.),
        ]],
    )?;
    assert_eq!(band.reduced_lines(axis, 1., 0.)?, band.runs());
    Ok(())
}
