//! What inspection reports about each series: its kind, its size and a
//! bounded selection of its exact samples.
use super::{Kind, PlotData, PlotSeries};
use pert_ui::InspectValue;

/// Samples reported for one series.
const LIMIT: usize = 64;
/// Parts of a longer series that each contribute a lowest and a highest sample
/// besides its two ends.
const BUCKETS: usize = (LIMIT - 2) / 2;

/// Properties of one series that depend on its data alone.
pub(super) type Summary = Vec<(String, InspectValue)>;

/// Scans every series of a snapshot once.
pub(super) fn summarize(data: &PlotData) -> Vec<Summary> {
    #[cfg(test)]
    SCANS.with(|scans| scans.set(scans.get() + 1));
    data.series().iter().map(series).collect()
}

fn series(series: &PlotSeries) -> Summary {
    let (kind, level) = match &series.kind {
        Kind::Line => ("line", None),
        Kind::Points => ("points", None),
        Kind::Area(level) => ("area", Some(*level)),
        Kind::Band(_) => ("band", None),
        Kind::Bars(level, _) => ("bars", Some(*level)),
        Kind::Horizontal(level) => ("horizontal", Some(*level)),
        Kind::Vertical(level) => ("vertical", Some(*level)),
    };
    let mut summary = vec![("kind".to_owned(), InspectValue::Text(kind.to_owned()))];
    if let Some(level) = level {
        summary.push(("level".to_owned(), InspectValue::Number(level)));
    }
    if matches!(series.kind, Kind::Horizontal(_) | Kind::Vertical(_)) {
        return summary;
    }
    let count = series.runs().iter().map(Vec::len).sum::<usize>();
    summary.extend([
        ("count".to_owned(), InspectValue::Number(count as f64)),
        (
            "runs".to_owned(),
            InspectValue::Number(series.runs().len() as f64),
        ),
        ("samples".to_owned(), samples(series, count)),
    ]);
    summary
}

/// The retained samples in source order, grouped by their original run.
fn samples(series: &PlotSeries, count: usize) -> InspectValue {
    let kept = keep(count, extent(series));
    let mut kept = kept.into_iter().peekable();
    let mut runs = Vec::new();
    let mut start = 0;
    for (index, run) in series.runs().iter().enumerate() {
        let end = start + run.len();
        let mut group = Vec::new();
        while let Some(position) = kept.next_if(|position| *position < end) {
            group.push(sample(series, index, position - start, position));
        }
        if !group.is_empty() {
            runs.push(InspectValue::List(group));
        }
        start = end;
    }
    InspectValue::List(runs)
}

/// One sample as the application supplied it.
fn sample(series: &PlotSeries, run: usize, offset: usize, position: usize) -> InspectValue {
    let (x, y) = series.runs()[run][offset];
    let values = match &series.kind {
        Kind::Band(upper) => vec![x, y, upper[run][offset]],
        Kind::Bars(_, bars) => {
            let (start, end, value) = bars[position];
            vec![start, end, value]
        }
        _ => vec![x, y],
    };
    InspectValue::List(values.into_iter().map(InspectValue::Number).collect())
}

/// The value that can make a sample the lowest and the one that can make it
/// the highest, in source order. They differ for a band only.
fn extent(series: &PlotSeries) -> impl Iterator<Item = (f64, f64)> {
    series.runs().iter().enumerate().flat_map(move |(r, run)| {
        run.iter().enumerate().map(move |(i, &(_, y))| {
            let high = match &series.kind {
                Kind::Band(upper) => upper[r][i],
                _ => y,
            };
            (y, high)
        })
    })
}

/// Ascending positions of the samples to report. `values` has `count` items.
fn keep(count: usize, values: impl Iterator<Item = (f64, f64)>) -> Vec<usize> {
    if count <= LIMIT {
        return (0..count).collect();
    }
    let inner = count - 2;
    let mut values = values.enumerate().skip(1);
    let mut kept = vec![0];
    for bucket in 0..BUCKETS {
        let length = bound(bucket + 1, inner) - bound(bucket, inner);
        let mut extremes: Option<[(usize, f64); 2]> = None;
        for (position, (low, high)) in values.by_ref().take(length) {
            let [lowest, highest] = extremes.get_or_insert([(position, low), (position, high)]);
            // Strict, so the earliest of equal samples stays.
            if low < lowest.1 {
                *lowest = (position, low);
            }
            if high > highest.1 {
                *highest = (position, high);
            }
        }
        if let Some([(low, _), (high, _)]) = extremes {
            kept.push(low.min(high));
            if low != high {
                kept.push(low.max(high));
            }
        }
    }
    kept.push(count - 1);
    kept
}

/// The first of `inner` samples that belongs to `bucket`, rounded down. The
/// product can exceed a 32-bit `usize`.
fn bound(bucket: usize, inner: usize) -> usize {
    (bucket as u64 * inner as u64 / BUCKETS as u64) as usize
}

#[cfg(test)]
thread_local! {
    /// How many snapshots this thread has scanned.
    pub(super) static SCANS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
mod tests;
