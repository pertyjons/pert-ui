use super::*;

type Result = std::result::Result<(), Box<dyn std::error::Error>>;

fn axis() -> PlotAxis {
    PlotAxis::linear(0., 10.).unwrap()
}
fn data(y: f64) -> std::result::Result<PlotData, PlotError> {
    PlotData::new([PlotSeries::line(PlotSeriesId::new(), [(1., y)])?])
}
/// Where the scanned samples are stored, which a new scan changes.
fn scan(plot: &Plot) -> Option<*const Summary> {
    plot.summary.get().map(|summary| summary.as_ptr())
}

#[test]
fn a_snapshot_is_scanned_once_while_it_is_shown() -> Result {
    let ui = Runtime::with_fonts(FontSource::none());
    let source = ui.signal(data(1.)?);
    let describe = || Plot::bound(axis(), axis(), source.read_only());
    let mut plot = describe();
    plot.data = source.get()?;
    plot.refresh_ids();
    assert_eq!(scan(&plot), None, "nothing is scanned until asked for");
    let first = plot.inspect();
    let scanned = scan(&plot);
    assert!(scanned.is_some());
    plot.hidden.insert(plot.data.series()[0].id().clone());
    assert_ne!(plot.inspect(), first, "visibility is read anew");
    assert_eq!(scan(&plot), scanned);
    plot.reconcile(describe());
    assert_eq!(scan(&plot), scanned, "the same source keeps the snapshot");
    // Another snapshot of the same numbers.
    let series = plot.data.series().to_vec();
    plot.reconcile(Plot::new(axis(), axis(), series)?);
    assert_eq!(scan(&plot), None);
    Ok(())
}

fn noto() -> std::result::Result<Runtime, Box<dyn std::error::Error>> {
    let ui = Runtime::with_fonts(FontSource::fixed(
        FontData::from_static(pert_ui_noto::SANS),
        FontData::from_static(pert_ui_noto::SANS_MONO),
    )?);
    ui.set_viewport(Viewport::new(500., 300., 1.)?)?;
    Ok(ui)
}

#[test]
fn a_mounted_plot_scans_again_only_for_other_data() -> Result {
    let mut ui = noto()?;
    let (a, b) = (data(1.)?, data(2.)?);
    let source = ui.signal(a.clone());
    let log = PlotAxis::log(1., 10.)?;
    ui.mount_tree(Plot::bound(axis(), log, source.read_only()).key("plot"))?;
    ui.flush(ui.now())?;
    let scans = |ui: &Runtime| {
        let before = inspection::SCANS.get();
        let _ = ui.inspect();
        inspection::SCANS.get() - before
    };
    let _ = ui.inspect();
    assert_eq!(scans(&ui), 0);
    ui.set_viewport(Viewport::new(300., 200., 1.)?)?;
    ui.flush(ui.now())?;
    assert_eq!(scans(&ui), 0, "a resize keeps the scan");
    source.set(data(-1.)?)?;
    assert!(ui.flush(ui.now()).is_err());
    assert_eq!(scans(&ui), 0, "refused data leaves what is shown");
    // Debug builds inspect after each update, so count from before it.
    let before = inspection::SCANS.get();
    for snapshot in [b, a] {
        source.set(snapshot)?;
        ui.flush(ui.now())?;
        let _ = ui.inspect();
    }
    assert_eq!(inspection::SCANS.get() - before, 2, "each once, A again");
    Ok(())
}

#[test]
fn an_accepted_snapshot_releases_the_painted_one() -> Result {
    let mut ui = noto()?;
    let first = data(1.)?;
    let shown = std::sync::Arc::downgrade(&first.0);
    let source = ui.signal(first);
    ui.mount_tree(Plot::bound(axis(), axis(), source.read_only()).key("plot"))?;
    ui.flush(ui.now())?;
    ui.paint()?;
    let _ = ui.inspect();
    assert!(shown.upgrade().is_some());
    source.set(data(2.)?)?;
    ui.flush(ui.now())?;
    assert!(shown.upgrade().is_none(), "nothing keeps the replaced data");
    Ok(())
}
