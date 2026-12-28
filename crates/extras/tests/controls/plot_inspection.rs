//! The data a mounted plot reports to inspection.
use pert_ui::*;
use pert_ui_extras::plot::*;
use std::collections::BTreeMap;

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;
type Entry = BTreeMap<String, InspectValue>;

fn axis() -> PlotAxis {
    PlotAxis::linear(0., 10.).unwrap()
}
fn line(id: &PlotSeriesId, y: f64) -> Result<PlotSeries> {
    Ok(PlotSeries::line(id.clone(), [(1., y), (2., y)])?)
}
fn entries(ui: &Runtime) -> Vec<Entry> {
    let tree = ui.inspect();
    let mut plots =
        tree.components
            .iter()
            .filter_map(|c| match c.details.properties.get("series") {
                Some(InspectValue::List(series)) => Some(series.clone()),
                _ => None,
            });
    let series = plots.next().unwrap_or_default().into_iter();
    series
        .map(|entry| match entry {
            InspectValue::Object(entry) => entry,
            other => panic!("not an entry: {other:?}"),
        })
        .collect()
}
/// The y of a series' first sample.
fn first(entry: &Entry) -> f64 {
    let InspectValue::List(runs) = &entry["samples"] else {
        panic!("no runs");
    };
    let InspectValue::List(run) = &runs[0] else {
        panic!("no run");
    };
    match &run[0] {
        InspectValue::List(sample) => match sample[1] {
            InspectValue::Number(y) => y,
            ref other => panic!("not a number: {other:?}"),
        },
        other => panic!("not a sample: {other:?}"),
    }
}

/// The element's label names a plot, so that several can be told apart.
#[test]
fn a_plot_is_named_by_its_label_alone() -> Result {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(500., 600., 1.)?)?;
    let plot = || -> Result<Plot> {
        let series = [line(&PlotSeriesId::new(), 5.)?];
        Ok(Plot::new(axis(), axis(), series)?)
    };
    ui.mount_tree(
        Column::new([
            plot()?.key("labeled").with_label("North temperature"),
            plot()?.key("unlabeled"),
        ])
        .key("plots"),
    )?;
    let tree = ui.inspect();
    let name = |key: &str| {
        let plot = tree.components.iter().find(|c| c.key == key);
        plot.and_then(|c| c.details.semantics.as_ref())
            .map(|semantics| semantics.name.as_deref())
    };
    assert_eq!(name("labeled"), Some(Some("North temperature")));
    assert_eq!(name("unlabeled"), Some(None));
    Ok(())
}

#[test]
fn a_waveform_is_reported_behind_many_reference_lines_and_outside_the_window() -> Result {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(500., 300., 1.)?)?;
    let mut series = Vec::new();
    for level in 0..16 {
        let line = PlotSeries::horizontal(PlotSeriesId::new(), f64::from(level))?;
        series.push(line.label(format!("Limit {level}")));
    }
    let wave = (0..1000).map(|i| (f64::from(i), if i == 500 { 77. } else { 0. }));
    series.push(PlotSeries::line(PlotSeriesId::new(), wave)?.label("Wave"));
    ui.mount_tree(Plot::new(axis(), axis(), series)?.key("plot"))?;
    ui.flush(ui.now())?;
    let entries = entries(&ui);
    assert_eq!(entries.len(), 17);
    assert_eq!(entries[3]["label"], InspectValue::Text("Limit 3".into()));
    assert_eq!(entries[3]["level"], InspectValue::Number(3.));
    assert!(!entries[3].contains_key("samples"));
    assert_eq!(entries[16]["count"], InspectValue::Number(1000.));
    let InspectValue::List(runs) = &entries[16]["samples"] else {
        return Err("no runs".into());
    };
    let InspectValue::List(run) = &runs[0] else {
        return Err("no run".into());
    };
    assert!(run.len() <= 64);
    let sample = |x, y| InspectValue::List(vec![InspectValue::Number(x), InspectValue::Number(y)]);
    assert_eq!(run.first(), Some(&sample(0., 0.)));
    assert_eq!(run.last(), Some(&sample(999., 0.)));
    assert!(run.contains(&sample(500., 77.)));
    Ok(())
}

#[test]
fn the_report_follows_the_data_that_is_shown() -> Result {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(500., 300., 1.)?)?;
    let id = PlotSeriesId::new();
    let log = PlotAxis::log(1., 10.)?;
    let (a, b) = (
        PlotData::new([line(&id, 2.)?])?,
        PlotData::new([line(&id, 3.)?])?,
    );
    let data = ui.signal(a.clone());
    let root = ui.mount_tree(
        Element::new("root", Container::default()).children([Plot::bound(
            axis(),
            log,
            data.read_only(),
        )
        .key("plot")]),
    )?;
    let shown = |ui: &mut Runtime| -> Result<f64> {
        ui.flush(ui.now())?;
        Ok(first(&entries(ui)[0]))
    };
    assert_eq!(shown(&mut ui)?, 2.);
    data.set(b)?;
    assert_eq!(shown(&mut ui)?, 3.);
    data.set(a)?;
    assert_eq!(shown(&mut ui)?, 2.);
    data.set(PlotData::new([line(&id, -1.)?])?)?;
    assert!(ui.flush(ui.now()).is_err(), "a logarithmic axis refuses it");
    assert_eq!(first(&entries(&ui)[0]), 2., "the last accepted data");
    data.set(PlotData::new([line(&id, 4.)?])?)?;
    assert_eq!(shown(&mut ui)?, 4.);
    // Fixed data, and then another source.
    ui.reconcile_children(
        &root,
        vec![Plot::new(axis(), log, [line(&id, 5.)?])?.key("plot")],
    )?;
    assert_eq!(shown(&mut ui)?, 5.);
    let other = ui.signal(PlotData::new([line(&id, 6.)?])?);
    ui.reconcile_children(
        &root,
        vec![Plot::bound(axis(), log, other.read_only()).key("plot")],
    )?;
    assert_eq!(shown(&mut ui)?, 6.);
    Ok(())
}
