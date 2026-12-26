use super::*;
use crate::plot::PlotSeriesId;

type Result = std::result::Result<(), Box<dyn std::error::Error>>;

fn id() -> PlotSeriesId {
    PlotSeriesId::new()
}
fn number(value: f64) -> InspectValue {
    InspectValue::Number(value)
}
fn text(value: &str) -> InspectValue {
    InspectValue::Text(value.into())
}
fn list<const N: usize>(values: [f64; N]) -> InspectValue {
    InspectValue::List(values.map(number).into())
}
fn runs<const N: usize>(runs: [Vec<InspectValue>; N]) -> InspectValue {
    InspectValue::List(runs.map(InspectValue::List).into())
}
fn summary<const N: usize>(entries: [(&str, InspectValue); N]) -> Summary {
    entries.map(|(key, value)| (key.to_owned(), value)).into()
}
/// The positions kept of values that are both lowest and highest candidates.
fn kept(values: &[f64]) -> Vec<usize> {
    keep(values.len(), values.iter().map(|&value| (value, value)))
}

#[test]
fn every_kind_reports_the_numbers_it_was_given() -> Result {
    let cases = [
        (
            PlotSeries::line_runs(id(), [vec![(0.1, 1.), (1., 2.)], vec![(3., -4.)]])?,
            summary([
                ("kind", text("line")),
                ("count", number(3.)),
                ("runs", number(2.)),
                (
                    "samples",
                    runs([vec![list([0.1, 1.]), list([1., 2.])], vec![list([3., -4.])]]),
                ),
            ]),
        ),
        (
            PlotSeries::points(id(), [(1., 2.)])?,
            summary([
                ("kind", text("points")),
                ("count", number(1.)),
                ("runs", number(1.)),
                ("samples", runs([vec![list([1., 2.])]])),
            ]),
        ),
        (
            PlotSeries::area(id(), -1., [[(1., 2.)]])?,
            summary([
                ("kind", text("area")),
                ("level", number(-1.)),
                ("count", number(1.)),
                ("runs", number(1.)),
                ("samples", runs([vec![list([1., 2.])]])),
            ]),
        ),
        (
            PlotSeries::band(id(), [vec![(1., 2., 3.)], vec![(4., 5., 6.), (7., 8., 9.)]])?,
            summary([
                ("kind", text("band")),
                ("count", number(3.)),
                ("runs", number(2.)),
                (
                    "samples",
                    runs([
                        vec![list([1., 2., 3.])],
                        vec![list([4., 5., 6.]), list([7., 8., 9.])],
                    ]),
                ),
            ]),
        ),
        (
            PlotSeries::bars(id(), 0.5, [(0., 0.3, 7.), (0.3, 1., 8.)])?,
            summary([
                ("kind", text("bars")),
                ("level", number(0.5)),
                ("count", number(2.)),
                ("runs", number(1.)),
                (
                    "samples",
                    runs([vec![list([0., 0.3, 7.]), list([0.3, 1., 8.])]]),
                ),
            ]),
        ),
        (
            PlotSeries::line(id(), [])?,
            summary([
                ("kind", text("line")),
                ("count", number(0.)),
                ("runs", number(0.)),
                ("samples", runs([])),
            ]),
        ),
        (
            PlotSeries::horizontal(id(), 3.)?,
            summary([("kind", text("horizontal")), ("level", number(3.))]),
        ),
        (
            PlotSeries::vertical(id(), 4.)?,
            summary([("kind", text("vertical")), ("level", number(4.))]),
        ),
    ];
    for (input, expected) in cases {
        assert_eq!(series(&input), expected);
    }
    Ok(())
}

#[test]
fn a_long_series_keeps_its_ends_and_a_lone_spike() {
    let mut values: Vec<f64> = (0..1000).map(|i| f64::from(i % 7)).collect();
    values[517] = 90.;
    let kept = kept(&values);
    assert!(kept.len() <= LIMIT);
    assert_eq!((kept[0], kept[kept.len() - 1]), (0, 999));
    assert!(kept.contains(&517));
    assert!(kept.is_sorted_by(|a, b| a < b));
}

#[test]
fn the_limit_is_reached_and_never_passed() {
    let rising: Vec<f64> = (0..64).map(f64::from).collect();
    assert_eq!(kept(&rising), (0..64).collect::<Vec<_>>());
    // 63 samples in 31 parts: one part has three, of which the middle goes.
    let rising: Vec<f64> = (0..65).map(f64::from).collect();
    assert_eq!(kept(&rising).len(), LIMIT);
}

#[test]
fn ties_keep_the_earliest_and_order_follows_the_source() {
    // 62 samples in each part.
    let mut values = vec![0.; 2 + 31 * 62];
    let flat = kept(&values);
    assert_eq!(flat.len(), 2 + 31, "one for each flat part");
    assert_eq!(flat[..3], [0, 1, 63]);
    values[10] = 5.;
    values[12] = 5.;
    values[20] = -5.;
    values[21] = -5.;
    assert_eq!(kept(&values)[..4], [0, 10, 20, 63]);
}

#[test]
fn a_part_reaches_across_gaps_and_runs_without_a_sample_are_left_out() -> Result {
    let short = (0..200).map(|i| [(f64::from(i), f64::from(i))]);
    let result = series(&PlotSeries::line_runs(id(), short)?);
    let get = |key| result.iter().find(|(k, _)| k == key).map(|(_, v)| v);
    assert_eq!(get("runs"), Some(&number(200.)));
    let Some(InspectValue::List(reported)) = get("samples") else {
        return Err("no samples".into());
    };
    assert_eq!(
        reported.len(),
        LIMIT,
        "each kept sample is a run of its own"
    );
    Ok(())
}

#[test]
fn a_band_takes_its_lowest_and_highest_from_its_two_edges() {
    let mut values = vec![(0., 1.); 2 + 31 * 4];
    values[2].0 = -9.;
    values[3].1 = 9.;
    assert_eq!(keep(values.len(), values.into_iter())[..4], [0, 2, 3, 5]);
}

#[test]
fn bounds_hold_beyond_the_32_bit_product() {
    let inner = u32::MAX as usize - 2;
    assert_eq!((bound(0, inner), bound(BUCKETS, inner)), (0, inner));
    assert!((0..BUCKETS).all(|b| bound(b, inner) < bound(b + 1, inner)));
}
