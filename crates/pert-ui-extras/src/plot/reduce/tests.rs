use super::*;
use crate::plot::PlotSeriesId;
use crate::plot::{PlotAxis as Window, PlotScale as Scale};
use std::collections::BTreeMap;

#[test]
fn irregular_peaks_match_an_unreduced_column_oracle() -> Result<(), Box<dyn std::error::Error>> {
    let line = PlotSeries::line(
        PlotSeriesId::new(),
        (0..10001).map(|i| {
            let x = f64::from(i);
            (
                1. + x * x,
                match i % 79 {
                    1 => 300.,
                    4 => -80.,
                    _ => x.sin(),
                },
            )
        }),
    )?;
    for scale in [Scale::Linear, Scale::Log] {
        let axis = Window::new(scale, 1., 100000001.)?.map(173.)?;
        for density in [1., 1.25, 2.] {
            let mut bins = BTreeMap::<i32, Vec<Sample>>::new();
            for &sample in &line.runs()[0] {
                bins.entry((axis.pixel(sample.0)? * density).floor() as i32)
                    .or_default()
                    .push(sample);
            }
            let mut expected = Vec::new();
            for samples in bins.values() {
                let low = samples.iter().map(|s| s.1).reduce(f64::min).unwrap();
                let high = samples.iter().map(|s| s.1).reduce(f64::max).unwrap();
                let mut group = vec![
                    samples[0],
                    *samples.iter().find(|s| s.1 == low).unwrap(),
                    *samples.iter().find(|s| s.1 == high).unwrap(),
                    samples[samples.len() - 1],
                ];
                group.sort_by(|a, b| a.0.total_cmp(&b.0));
                group.dedup();
                expected.extend(group);
            }
            assert_eq!(line.reduced_lines(axis, density, 0.)?, [expected]);
        }
    }
    Ok(())
}

#[test]
fn preserve_same_column_breaks_singletons_and_crossings() -> Result<(), Box<dyn std::error::Error>>
{
    let line = PlotSeries::line_runs(
        PlotSeriesId::new(),
        [
            vec![(0., 0.), (10., 1.)],
            vec![(10.1, 2.)],
            vec![(10.2, 3.), (15., 4.)],
        ],
    )?;
    let axis = |a, b| Window::new(Scale::Linear, a, b)?.map(10.);
    let isolated = PlotSeries::line(PlotSeriesId::new(), [(10., 0.)])?;
    assert!(matches!(
        isolated.reduced_lines(axis(0., 20.)?, f64::MAX, 0.),
        Err(GeometryError::NonFinite)
    ));
    let runs = reduced_runs(&line, axis(0., 20.)?, 1., 0.)?;
    assert!(matches!(runs[1], std::borrow::Cow::Borrowed(_)));
    assert_eq!(runs[1].as_ref(), line.runs()[1]);
    assert_eq!(line.reduced_lines(axis(0., 20.)?, 1., 0.)?, line.runs());
    assert_eq!(
        line.reduced_lines(axis(2., 3.)?, 1., 0.)?,
        &line.runs()[..1]
    );
    assert!(line.reduced_lines(axis(10.01, 10.09)?, 1., 0.)?.is_empty());
    assert_eq!(line.reduced_lines(axis(10.01, 10.09)?, 1., 2.)?.len(), 2);
    Ok(())
}
