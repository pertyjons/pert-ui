//! Keep first, low, high and last in source order per occupied physical
//! column. Each output slice is a single continuous run.
use super::{Kind, PlotMapping, PlotSeries};
use pert_ui::GeometryError;

type Sample = (f64, f64);
type Run<'a> = std::borrow::Cow<'a, [Sample]>;

impl PlotSeries {
    /// Returns visible line runs for a custom painter, preserving crossing
    /// neighbors and the first, lowest, highest and last samples per physical
    /// column, in input order. Each run stays independent. Pass the painter
    /// pixel scale and a nonnegative logical margin for strokes or shadows.
    /// Allocates proportional to the retained samples. Use the original
    /// [Self::runs] for hit testing and exact values. Bands retain indices
    /// from both edges and return lower samples. Area crossings split bins.
    /// The plot itself draws points and bars without line reduction.
    ///
    /// ```
    /// use pert_ui_extras::plot::{PlotAxis, PlotSeries, PlotSeriesId};
    /// let axis = PlotAxis::log(1., 100.)?.map(600.)?;
    /// let line = PlotSeries::line(PlotSeriesId::new(), [(1., 7.), (10., 9.)])?;
    /// let runs = line.reduced_lines(axis, 1.25, 2.)?;
    /// assert_eq!(runs, line.runs());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    /// Rejects invalid scale or reach, nonpositive x on a logarithmic
    /// mapping and unrepresentable coordinates.
    pub fn reduced_lines(
        &self,
        x: PlotMapping,
        scale: f64,
        reach: f64,
    ) -> Result<Vec<Vec<(f64, f64)>>, GeometryError> {
        Ok(reduced_runs(self, x, scale, reach)?
            .into_iter()
            .map(Run::into_owned)
            .collect())
    }
}

// The public adapter owns its result. The painter can instead borrow
// singleton runs without allocating a temporary vector per isolated dot.
pub(super) fn reduced_runs(
    series: &PlotSeries,
    x: PlotMapping,
    scale: f64,
    reach: f64,
) -> Result<Vec<Run<'_>>, GeometryError> {
    if !scale.is_finite() || scale <= 0. {
        return Err(GeometryError::NonPositiveScale);
    }
    if !reach.is_finite() || reach < 0. {
        return Err(GeometryError::Negative);
    }
    if x.is_log() && series.runs().first().is_some_and(|r| r[0].0 <= 0.) {
        return Err(GeometryError::NonPositiveScale);
    }
    let low = x.value(-reach)?;
    let high = x.value(x.extent() + reach)?;
    let runs = series.runs();
    // PlotSeries guarantees nonempty, ordered runs, even across a gap.
    let first = runs.partition_point(|r| r[r.len() - 1].0 < low);
    let mut output = Vec::new();
    for (offset, run) in runs[first..]
        .iter()
        .take_while(|r| r[0].0 <= high)
        .enumerate()
    {
        if let [point] = run.as_slice() {
            if !(x.pixel(point.0)? * scale).is_finite() {
                return Err(GeometryError::NonFinite);
            }
            output.push(Run::Borrowed(run));
            continue;
        }
        let upper = if let Kind::Band(edges) = &series.kind {
            Some(&edges[first + offset])
        } else {
            None
        };
        let start = run.partition_point(|s| s.0 < low);
        let end = run.partition_point(|s| s.0 <= high);
        let mut points = Vec::new();
        // Keep the crossing neighbors outside the bins, even when there
        // are no interior samples.
        if start > 0 {
            points.push(run[start - 1]);
        }
        let mut index = start;
        while index < end {
            let column = (x.pixel(run[index].0)? * scale).floor();
            if !column.is_finite() {
                return Err(GeometryError::NonFinite);
            }
            let (mut min, mut max) = (index, index);
            let (mut top_min, mut top_max) = (index, index);
            let mut next = index + 1;
            while next < end && (x.pixel(run[next].0)? * scale).floor() == column {
                if let Kind::Area(base) = series.kind
                    && (run[index].1 < base) != (run[next].1 < base)
                {
                    break;
                }
                if let Some(top) = upper {
                    if top[next] < top[top_min] {
                        top_min = next;
                    }
                    if top[next] > top[top_max] {
                        top_max = next;
                    }
                }
                if run[next].1 < run[min].1 {
                    min = next;
                }
                if run[next].1 > run[max].1 {
                    max = next;
                }
                next += 1;
            }
            let mut previous = None;
            let mut retained = [index, min, max, top_min, top_max, next - 1];
            retained.sort_unstable();
            for i in retained {
                if Some(i) != previous {
                    points.push(run[i]);
                }
                previous = Some(i);
            }
            index = next;
        }
        if let Some(after) = run.get(end) {
            points.push(*after);
        }
        output.push(Run::Owned(points));
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plot::PlotSeriesId;
    use crate::plot::{PlotAxis as Window, PlotScale as Scale};
    use std::collections::BTreeMap;

    #[test]
    fn irregular_peaks_match_an_unreduced_column_oracle() -> Result<(), Box<dyn std::error::Error>>
    {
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
    fn preserve_same_column_breaks_singletons_and_crossings()
    -> Result<(), Box<dyn std::error::Error>> {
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
}
