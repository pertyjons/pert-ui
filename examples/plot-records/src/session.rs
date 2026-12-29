//! Exercise the same mounted components as the window.
use super::*;
use pert_ui::testing::*;
use std::time::Instant;

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

fn child(ui: &Runtime, parent: &WidgetId, key: &str) -> Result<WidgetId> {
    ui.find_descendant(parent, key)?
        .ok_or_else(|| format!("Missing {key}").into())
}

fn compare(rows: &DataSource<Reading>) -> Result {
    let project = |r: &Reading| (f64::from(r.hour), r.observed as f64);
    let id = PlotSeriesId::new();
    let start = Instant::now();
    let mapped = PlotSeries::line_from(id.clone(), rows, project)?;
    let adapter = start.elapsed();
    let start = Instant::now();
    let direct = PlotSeries::line(id, rows.iter().map(project))?;
    let iterator = start.elapsed();
    assert_eq!(direct.runs(), mapped.runs());
    let bytes = std::mem::size_of_val(mapped.runs()[0].as_slice());
    println!("Observed series: {bytes} sample bytes, adapter {adapter:?}, iterator {iterator:?}");
    Ok(())
}

pub(super) fn run() -> Result {
    let mut ui = crate::noto_runtime()?;
    ui.set_viewport(Viewport::new(920., 720., 1.)?)?;
    let (root, model) = mount_inner(&mut ui)?;
    Driver::new(&mut ui).settle()?;
    let has_trace_shadow = |scene: &pert_ui::DisplayList| {
        scene.commands().iter().any(|cmd| {
            matches!(
                cmd,
                pert_ui::DrawCommand::DrawShadow {
                    caster: pert_ui::ShadowCaster::Vector { .. },
                    ..
                }
            )
        })
    };
    let scene = ui.paint()?;
    assert!(!scene.gradients().is_empty());
    assert!(has_trace_shadow(&scene));
    let initial = model.current.get()?;
    compare(&initial.rows)?;
    let selection = model.table.selection();
    let body = child(&ui, &root, "body")?;
    let list = child(&ui, &root, "list")?;
    let subset = child(&ui, &root, "subset")?;
    let recent = child(&ui, &root, "recent")?;
    let bounds = ui
        .bounds(&child(&ui, &root, "chart")?)?
        .ok_or("Missing layout")?;
    let axes = chart::Axes::new(Size::new(bounds.width(), bounds.height())?, false)?
        .ok_or("Small plot")?;
    let point = |index: usize| -> Result<Point> {
        Ok(axes
            .at(initial.data.series()[1].runs()[0][index])?
            .offset(bounds.x(), bounds.y())?)
    };
    let last = &initial.rows.get(47).ok_or("Missing reading")?.key;
    assert!(ui.find_descendant(&body, last)?.is_none());
    Driver::new(&mut ui).click_at(point(47)?)?;
    assert!(selection.is_selected(last)?);
    assert_eq!(selection.active().get()?.as_ref(), Some(last));
    let row = child(&ui, &body, last)?;
    let selected_row = child(&ui, &list, last)?;
    let row_bounds = ui.bounds(&selected_row)?.ok_or("Missing list row")?;
    for field in ["hour", "difference"] {
        let text = ui
            .bounds(&child(&ui, &selected_row, field)?)?
            .ok_or("Missing list label")?;
        assert!(text.height() < row_bounds.height());
        assert!(
            (text.center().y() - row_bounds.center().y()).abs() < 0.5,
            "{text:?} {row_bounds:?}"
        );
        assert!(text.x() > row_bounds.x());
        assert!(text.x() + text.width() < row_bounds.x() + row_bounds.width());
        if field == "difference" {
            assert!(text.x() > row_bounds.center().x());
        }
    }
    let other = &initial.rows.get(46).ok_or("Missing reading")?.key;
    let item = child(&ui, &list, other)?;
    Driver::new(&mut ui).click(&item)?;
    assert!(selection.is_selected(other)?);
    Driver::new(&mut ui).click(&subset)?;
    // Adjacent hours 46 and 47 cast a stroke shadow, isolated hours 46 and 2 do not.
    selection.select([other.clone(), last.clone()])?;
    Driver::new(&mut ui).settle()?;
    assert!(has_trace_shadow(&ui.paint()?));
    let early = &initial.rows.get(2).ok_or("Missing early sample")?.key;
    selection.select([other.clone(), early.clone()])?;
    Driver::new(&mut ui).settle()?;
    assert!(selection.is_selected(other)? && selection.is_selected(early)?);
    assert!(!has_trace_shadow(&ui.paint()?));
    Driver::new(&mut ui).click_at(point(15)?)?;
    assert!(selection.is_selected(other)?);
    Driver::new(&mut ui).click(&subset)?;
    assert_eq!(model.current.get()?.data, initial.data);

    let cell = child(&ui, &row, "observed")?;
    let at = ui.bounds(&cell)?.ok_or("Missing cell")?.center();
    let mut driver = Driver::new(&mut ui);
    driver.click_at(at)?;
    driver.key(KeyCode::Enter)?;
    driver.type_text("99")?;
    driver.key(KeyCode::Enter)?;
    assert_eq!(model.current.get()?.data, initial.data);
    driver.key(KeyCode::Escape)?;
    driver.key(KeyCode::Enter)?;
    driver.type_text("27")?;
    driver.key(KeyCode::Enter)?;
    let edited = model.current.get()?;
    assert_ne!(edited.data, initial.data);
    assert_eq!(edited.rows.get(47).ok_or("Lost row")?.observed, 27);
    assert_eq!(edited.data.series()[1].runs()[0][47], (47., 27.));
    let order = TableSort {
        column: "observed".into(),
        direction: SortDirection::Descending,
    };
    model.sort(&order)?;
    Driver::new(&mut ui).settle()?;
    let _receipt = model.table.reveal(last.clone())?;
    Driver::new(&mut ui).settle()?;
    assert_eq!(ui.key(&ui.children(&body)?[0])?, last.as_str());
    assert_eq!(model.current.get()?.data, edited.data);

    let before = selection.selected().get()?;
    let mut driver = Driver::new(&mut ui);
    assert_eq!(
        driver.pointer(point(15)?, PointerKind::Press(PointerButton::Primary))?,
        pert_ui::InputOutcome::Handled
    );
    model.publish(edited.all.clone(), false)?;
    driver.settle()?;
    driver.pointer(point(15)?, PointerKind::Release(PointerButton::Primary))?;
    assert_eq!(selection.selected().get()?, before);
    let hidden = &edited.rows.get(15).ok_or("Missing early reading")?.key;
    selection.select([last.clone(), hidden.clone()])?;
    driver.click(&recent)?;
    assert!(selection.is_selected(hidden)?);
    let filtered = model.current.get()?;
    assert_eq!(filtered.rows.len(), 12);
    assert_eq!(filtered.data.series()[1].runs()[0][0].0, 36.);
    driver.click(&subset)?;
    let recent_axes = chart::Axes::new(Size::new(bounds.width(), bounds.height())?, true)?
        .ok_or("Small filtered plot")?;
    driver.click_at(recent_axes.at((47., 27.))?.offset(bounds.x(), bounds.y())?)?;
    assert!(selection.is_selected(last)?);
    assert!(!selection.is_selected(hidden)?);
    let first = filtered.rows.get(0).ok_or("Missing first row")?.clone();
    let mut second = first.clone();
    assert!(
        model
            .publish(DataSource::new([first.clone(), second.clone()]), true)
            .is_err()
    );
    second.key.clear();
    assert!(
        model
            .publish(DataSource::new([second.clone()]), true)
            .is_err()
    );
    second.key = "distinct".into();
    assert!(
        model
            .publish(DataSource::new([first, second]), true)
            .is_err()
    );
    assert_eq!(model.current.get()?.data, filtered.data);
    driver.click(&recent)?;
    assert_eq!(model.current.get()?.rows.len(), 48);
    ui.paint()?;
    Ok(())
}
