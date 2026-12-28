use pert_ui::{
    testing::{Driver, HostIntegration},
    *,
};
use pert_ui_extras::plot::*;

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

fn runtime() -> Result<Runtime> {
    let ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(704., 404., 1.25)?)?;
    Ok(ui)
}

fn boxes(ui: &mut Runtime) -> Result<Vec<Rect>> {
    ui.flush(ui.now())?;
    Ok(ui
        .paint()?
        .commands()
        .iter()
        .filter_map(|c| match c {
            DrawCommand::DrawShadow {
                caster: ShadowCaster::Shape { rect, .. },
                ..
            } => Some(*rect),
            _ => None,
        })
        .collect())
}
fn label(x: f64, y: f64) -> Result<PlotAnnotation> {
    Ok(PlotAnnotation::at(x, y)?.label("Peak").value("7 V").shadow(
        Shadow::new(Length::from(2)),
        Color::from_srgb8(0, 0, 0, 255),
    ))
}
#[test]
fn persistent_labels_do_not_require_hover_or_retarget_on_replacement() -> Result {
    let mut ui = runtime()?;
    let id = PlotSeriesId::new();
    let line = PlotSeries::line(id.clone(), [(5., 7.), (8., 4.)])?;
    assert!(matches!(
        line.clone().annotate(label(5., 4.)?),
        Err(PlotError::MissingPoint(_))
    ));
    assert!(PlotAnnotation::at(f64::NAN, 0.).is_err());
    let data = ui.signal(PlotData::new([line.annotate(label(5., 7.)?)?])?);
    let axis = PlotAxis::linear(0., 10.)?;
    let link = PlotLink::new(&ui, axis);
    let _root = ui.mount_tree(
        Plot::bound(&link, axis, data.read_only())
            .annotation(label(5., 7.)?)
            .key("plot"),
    )?;
    let original = boxes(&mut ui)?;
    assert_eq!(original.len(), 2);
    assert!(!original[0].intersects(original[1]));
    link.set_window(PlotAxis::linear(4., 8.)?)?;
    let moved = boxes(&mut ui)?;
    assert_eq!(moved.len(), 2);
    assert!(moved[0].x() < original[0].x());
    link.set_window(PlotAxis::linear(6., 8.)?)?;
    assert!(boxes(&mut ui)?.is_empty());
    data.set(PlotData::new([PlotSeries::line(
        id,
        [(5., 1.), (8., 4.)],
    )?])?)?;
    link.set_window(axis)?;
    assert_eq!(boxes(&mut ui)?.len(), 1);
    Ok(())
}

#[test]
fn snap_pan_reset_and_hide_by_id() -> Result {
    let mut ui = runtime()?;
    let x = PlotAxis::linear(0., 10.)?;
    let link = PlotLink::new(&ui, x);
    let first = PlotSeries::line(PlotSeriesId::new(), [(5., 7.)])?.annotate(label(5., 7.)?)?;
    let second = PlotSeries::line(PlotSeriesId::new(), [(3., 2.)])?;
    let data = ui.signal(PlotData::new([first.clone(), second.clone()])?);
    let enabled = ui.signal(true);
    let _root = ui.mount_tree(
        Plot::bound(&link, x, data.read_only())
            .enabled(&enabled)
            .key("plot"),
    )?;
    assert_eq!(boxes(&mut ui)?.len(), 1);
    let at = Point::new(355., 143.)?;
    let mut d = Driver::new(&mut ui);
    d.pointer(at, PointerKind::Move)?;
    assert_eq!(link.cursor().get()?, None);
    d.click_at(at)?;
    assert_eq!(link.cursor().get()?, Some(5.));
    d.key(KeyCode::Equal)?;
    let zoom = link.window().get()?;
    assert_ne!(zoom, x);
    d.drag(at, at.offset(90., 0.)?)?;
    assert_ne!(link.window().get()?, zoom);
    d.key(KeyCode::Home)?;
    assert_eq!(link.window().get()?, x);
    d.key(KeyCode::Escape)?;
    assert_eq!(link.cursor().get()?, None);
    d.click_at(Point::new(90., 28.)?)?;
    assert!(boxes(&mut ui)?.is_empty());
    data.set(PlotData::new([second, first])?)?;
    assert!(boxes(&mut ui)?.is_empty());
    enabled.set(false)?;
    Driver::new(&mut ui).settle()?;
    Driver::new(&mut ui).click_at(at)?;
    assert_eq!(link.cursor().get()?, None);
    Ok(())
}

#[test]
fn log_refusal_and_recovery() -> Result {
    let mut ui = runtime()?;
    let axis = PlotAxis::log(1., 10.)?;
    let line = PlotSeries::line(PlotSeriesId::new(), [(5., 7.)])?.annotate(label(5., 7.)?)?;
    for invalid in [
        PlotSeries::bars(PlotSeriesId::new(), 1., [(0., 2., 3.)])?,
        PlotSeries::band(PlotSeriesId::new(), [[(0., 1., 2.)]])?,
    ] {
        assert!(matches!(
            Plot::new(axis, axis, [invalid]),
            Err(PlotError::LogDomain(_, 0))
        ));
    }
    let bad_x = PlotSeries::line_runs(PlotSeriesId::new(), [[(0., 1.)], [(1., 2.)]])?;
    assert!(matches!(
        Plot::new(axis, axis, [bad_x]),
        Err(PlotError::LogDomain(_, 0))
    ));
    let bad_y = PlotSeries::line_runs(PlotSeriesId::new(), [[(1., 1.)], [(2., 0.)]])?;
    assert!(matches!(
        Plot::new(axis, axis, [bad_y]),
        Err(PlotError::LogDomain(_, 1))
    ));
    let bad = PlotSeries::line(PlotSeriesId::new(), [(5., 0.)])?;
    assert!(matches!(
        Plot::new(axis, axis, [bad.clone()]),
        Err(PlotError::LogDomain(_, 0))
    ));
    let data = ui.signal(PlotData::new([line])?);
    let _root = ui.mount_tree(Plot::bound(axis, axis, data.read_only()).key("plot"))?;
    assert_eq!(boxes(&mut ui)?.len(), 1);
    data.set(PlotData::new([bad])?)?;
    assert!(matches!(
        ui.flush(ui.now()),
        Err(RuntimeError::Application(_))
    ));
    data.set(PlotData::new([])?)?;
    assert!(boxes(&mut ui)?.is_empty());
    Ok(())
}

#[test]
fn all_relative_paints_and_vector_shadows_record() -> Result {
    let mut ui = runtime()?;
    let axis = PlotAxis::linear(0., 10.)?;
    let stops = [(0., Color::WHITE), (1., Color::from_srgb8(0, 0, 0, 255))];
    let center = Point::new(0.5, 0.5)?;
    let paints = [
        Gradient::linear(Point::new(0., 0.)?, Point::new(0., 1.)?, stops)?,
        Gradient::radial(center, Size::new(0.5, 0.5)?, 0., stops)?,
        Gradient::sweep(center, 0., 360., stops)?,
    ];
    let mut lines = Vec::new();
    for g in paints {
        let style = PlotStyle::default().gradient(g)?.shadow(
            Shadow::new(Length::from(2)),
            Color::from_srgb8(0, 0, 0, 255),
        );
        lines.push(
            PlotSeries::line_runs(
                PlotSeriesId::new(),
                [[(0., 1.), (2., 3.)], [(4., 1.), (6., 3.)]],
            )?
            .style(style),
        );
    }
    let _root = ui.mount_tree(Plot::new(axis, axis, lines)?.key("plot"))?;
    ui.flush(ui.now())?;
    let scene = ui.paint()?;
    assert!(scene.gradients().iter().any(|g| matches!(
        g.geometry(),
        GradientGeometry::Linear {
            axis: [0., 300.],
            ..
        }
    )));
    assert!(scene.gradients().iter().any(|g| matches!(
        g.geometry(),
        GradientGeometry::Radial {
            radii: [300., 150.],
            ..
        }
    )));
    assert!(scene.gradients().iter().any(|g| matches!(
        g.geometry(),
        GradientGeometry::Sweep {
            center: [352., 202.],
            ..
        }
    )));
    assert_eq!(
        scene
            .commands()
            .iter()
            .filter(|c| matches!(
                c,
                DrawCommand::DrawShadow {
                    caster: ShadowCaster::Vector { .. },
                    ..
                }
            ))
            .count(),
        6
    );
    Ok(())
}

#[test]
fn empty_and_disconnected_runs_never_retarget_a_caption() -> Result {
    let id = PlotSeriesId::new();
    assert!(
        PlotSeries::line(id.clone(), [])?
            .annotate(label(1., 2.)?)
            .is_err()
    );
    let line = PlotSeries::line_runs(id, [[(1., 2.)], [(3., 2.)]])?;
    assert!(line.clone().annotate(label(2., 2.)?).is_err());
    let line = line.annotate(label(3., 2.)?)?;
    let mut ui = runtime()?;
    let log = PlotAxis::log(1., 10.)?;
    let _root = ui.mount_tree(
        Plot::new(log, log, [line])?
            .annotation(label(-1., 1.)?)
            .annotation(label(3., 2.)?.label("W".repeat(300)))
            .key("plot"),
    )?;
    assert_eq!(boxes(&mut ui)?.len(), 1);
    Ok(())
}

#[test]
fn linked_panels_share_domain_across_widths_and_cancel_stale_presses() -> Result {
    let mut ui = runtime()?;
    let axis = PlotAxis::linear(0., 10.)?;
    let link = PlotLink::new(&ui, axis);
    let sample = || PlotSeries::line(PlotSeriesId::new(), [(5., 5.)]);
    let first = Plot::new(&link, axis, [sample()?])?.annotation(label(5., 5.)?);
    let second = Plot::new(&link, axis, [sample()?])?.annotation(label(5., 5.)?);
    let root = ui.mount_tree(
        Row::new([
            Container::new(first.key("one"))
                .size_limits(SizeLimits::new(
                    Size::ZERO,
                    Constraints::new(Some(276.), None)?,
                )?)
                .key("limited"),
            second.key("two").with_grow(2),
        ])
        .key("panels"),
    )?;
    let orig = boxes(&mut ui)?;
    assert_eq!(orig.len(), 2);
    let left = ui.find_descendant(&root, "one")?.ok_or("missing panel")?;
    let bounds = ui.bounds(&left)?.ok_or("missing bounds")?;
    assert!(bounds.width() < 350.);
    let at = bounds.center().offset(2., 1.)?;
    Driver::new(&mut ui).click_at(at)?;
    assert_eq!(link.cursor().get()?, Some(5.));
    let mut driver = Driver::new(&mut ui);
    driver.pointer(at, PointerKind::Press(PointerButton::Primary))?;
    link.set_window(PlotAxis::linear(4., 8.)?)?;
    driver.settle()?;
    driver.pointer(at, PointerKind::Release(PointerButton::Primary))?;
    assert_eq!(link.cursor().get()?, Some(5.));
    let after = boxes(&mut ui)?;
    assert_eq!(after.len(), 2);
    for (old, new) in orig.iter().zip(after) {
        assert!(new.x() < old.x());
    }
    Ok(())
}

#[test]
fn validate_and_draw_mixed_layers() -> Result {
    let id = PlotSeriesId::new;
    let axis = PlotAxis::log(1., 10.)?;
    assert!(PlotSeries::bars(id(), 2., [(1., 2., 3.), (1.9, 4., 5.)]).is_err());
    assert!(PlotSeries::bars(id(), 2., [(1., 1., 3.)]).is_err());
    assert!(PlotSeries::band(id(), [[(1., 4., 3.)]]).is_err());
    assert!(PlotSeries::horizontal(id(), f64::NAN).is_err());
    assert!(Plot::new(axis, axis, [PlotSeries::area(id(), 0., [[(1., 1.)]])?]).is_err());
    assert!(Plot::new(axis, axis, [PlotSeries::bars(id(), 1., [(0., 2., 3.)])?]).is_err());
    let mut ui = runtime()?;
    let series = [
        PlotSeries::band(id(), [[(1., 2., 4.), (3., 3., 5.)]])?.annotate(label(3., 5.)?)?,
        PlotSeries::area(id(), 2., [[(1., 1.), (4., 4.)]])?,
        PlotSeries::bars(id(), 3., [(1., 2., 5.), (2., 6., 1.)])?,
        PlotSeries::points(id(), [(2., 7.), (8., 4.)])?,
        PlotSeries::horizontal(id(), 4.)?,
        PlotSeries::vertical(id(), 8.)?.annotate(label(8., 7.)?)?,
    ];
    let _root = ui.mount_tree(Plot::new(axis, axis, series)?.key("mixed"))?;
    assert_eq!(boxes(&mut ui)?.len(), 2);
    Ok(())
}

#[test]
fn band_upper_snaps_and_reference_labels_require_a_match() -> Result {
    let id = PlotSeriesId::new;
    let axis = PlotAxis::linear(0., 10.)?;
    let mut ui = runtime()?;
    let link = PlotLink::new(&ui, axis);
    let band = PlotSeries::band(id(), [[(2., 1., 4.), (5., 2., 7.)]])?;
    assert!(band.clone().annotate(label(5., 5.)?).is_err());
    assert!(
        PlotSeries::horizontal(id(), 7.)?
            .annotate(label(5., 8.)?)
            .is_err()
    );
    assert!(
        PlotSeries::vertical(id(), 5.)?
            .annotate(label(4., 8.)?)
            .is_err()
    );
    assert!(matches!(
        PlotSeries::area(id(), f64::INFINITY, [[(1., 1.)]]),
        Err(PlotError::InvalidLevel(_))
    ));
    let _root = ui.mount_tree(Plot::new(&link, axis, [band])?.key("band"))?;
    Driver::new(&mut ui).settle()?;
    assert!(
        ui.paint()?
            .commands()
            .iter()
            .any(|c| matches!(c, DrawCommand::DrawVector { .. }))
    );
    Driver::new(&mut ui).click_at(Point::new(355., 143.)?)?;
    assert_eq!(link.cursor().get()?, Some(5.));
    Ok(())
}

#[test]
fn cpu_renders_permanent_labels_and_a_gradient_across_a_gap() -> Result {
    let mut ui = runtime()?;
    let x = PlotAxis::linear(0., 10.)?;
    let red = Color::from_srgb8(255, 0, 0, 255);
    let blue = Color::from_srgb8(0, 0, 255, 255);
    let shadow = Color::from_srgb8(0, 0, 0, 125);
    let gradient = Gradient::linear(
        Point::new(0., 0.)?,
        Point::new(1., 0.)?,
        [(0., red), (1., blue)],
    )?;
    let style = PlotStyle::default()
        .gradient(gradient)?
        .width(Length::from(6))
        .shadow(Shadow::new(Length::from(3)), shadow);
    let line = PlotSeries::line_runs(
        PlotSeriesId::new(),
        [[(0., 5.), (4., 5.)], [(6., 5.), (10., 5.)]],
    )?
    .style(style)
    .annotate(label(4., 5.)?.background(red))?
    .annotate(label(6., 5.)?.background(blue))?;
    let _root = ui.mount_tree(Plot::new(x, x, [line])?.key("colored"))?;
    let rects = boxes(&mut ui)?;
    let scale = ui.viewport().scale() as f32;
    let image = pert_ui::cpu::CpuRenderer::new().render(&ui.paint()?)?;
    let pixel = |x: f32, y: f32| {
        let i = ((y * scale) as usize * image.width() as usize + (x * scale) as usize) * 4;
        &image.pixels()[i..i + 3]
    };
    let left = pixel(232., 202.);
    let right = pixel(472., 202.);
    assert!(left[0] > left[2] && right[2] > right[0]);
    assert!(left[2] > 10 && right[0] > 10);
    assert_eq!(rects.len(), 2);
    assert_eq!(pixel(rects[0].x() + 4., rects[0].center().y()), [255, 0, 0]);
    assert_eq!(pixel(rects[1].x() + 4., rects[1].center().y()), [0, 0, 255]);
    Ok(())
}

#[test]
fn keyboard_legend_and_point_events_do_not_echo_remote_writes() -> Result {
    use std::{cell::RefCell, rc::Rc};
    let mut ui = runtime()?;
    let axis = PlotAxis::linear(0., 10.)?;
    let id = PlotSeriesId::new();
    let line =
        PlotSeries::line(id.clone(), [(3., 2.), (5., 5.), (7., 4.)])?.annotate(label(5., 5.)?)?;
    let data = PlotData::new([line, PlotSeries::points(PlotSeriesId::new(), [(8., 1.)])?])?;
    let source = ui.signal(data.clone());
    let link = PlotLink::new(&ui, axis);
    let events = Rc::new(RefCell::new(Vec::new()));
    let record = events.clone();
    let _root = ui.mount_tree(
        Plot::bound(&link, axis, source.read_only())
            .on_event(move |_, e| {
                record.borrow_mut().push(e);
                Ok(())
            })
            .key("linked"),
    )?;
    assert_eq!(boxes(&mut ui)?.len(), 1);
    let mut d = Driver::new(&mut ui);
    d.click_at(Point::new(355., 203.)?)?;
    assert!(
        matches!(&events.borrow()[..],[PlotEvent::Point(snapshot,series,5.,5.)] if *snapshot==data && series==&id)
    );
    d.key(KeyCode::Tab)?;
    d.key(KeyCode::Space)?;
    assert!(
        matches!(events.borrow().last(),Some(PlotEvent::Visibility(series,false)) if series==&id)
    );
    assert!(boxes(&mut ui)?.is_empty());
    let mut d = Driver::new(&mut ui);
    d.key(KeyCode::Space)?;
    assert!(
        matches!(events.borrow().last(),Some(PlotEvent::Visibility(series,true)) if series==&id)
    );
    let right = KeyChord::new(
        CommandKey::Named(KeyCode::ArrowRight),
        Modifiers {
            shift: true,
            ..Modifiers::default()
        },
    );
    d.chord(right, KeyCode::ArrowRight)?;
    assert_eq!(link.cursor().get()?, Some(7.));
    let before = events.borrow().len();
    link.set_cursor(None)?;
    link.set_window(PlotAxis::linear(2., 9.)?)?;
    d.settle()?;
    assert_eq!(events.borrow().len(), before);
    Ok(())
}

#[test]
fn wrong_runtime_and_invalid_log_band_are_rejected() -> Result {
    let mut ui = runtime()?;
    let axis = PlotAxis::log(1., 10.)?;
    let band = PlotSeries::band(PlotSeriesId::new(), [[(2., -3., -1.)]])?;
    assert!(matches!(
        Plot::new(axis, axis, [band]),
        Err(PlotError::LogDomain(_, 0))
    ));
    let foreign = runtime()?;
    let link = PlotLink::new(&foreign, axis);
    let _root = ui.mount_tree(Plot::new(&link, axis, [])?.key("foreign"))?;
    assert!(matches!(
        ui.flush(ui.now()),
        Err(RuntimeError::ForeignRuntime)
    ));
    Ok(())
}

#[test]
fn cursor_reuses_tick_layouts_and_hidden_ticks_skip_formatting() -> Result {
    let mut ui = runtime()?;
    let axis = PlotAxis::linear(0., 10.)?;
    let link = PlotLink::new(&ui, axis);
    let count = std::rc::Rc::new(std::cell::Cell::new(0));
    let calls = count.clone();
    let style = PlotAxisStyle::default().title("Time").format(move |x| {
        calls.set(calls.get() + 1);
        format!("{x} s")
    });
    let y = PlotAxisStyle::default()
        .ticks(false)
        .grid(false)
        .title("Voltage")
        .extra_gutter(Length::from(12))
        .format(|_| panic!("hidden"));
    let chart = Plot::new(&link, axis, [])?.x_style(style).y_style(y);
    let _root = ui.mount_tree(chart.key("axes"))?;
    boxes(&mut ui)?;
    let first = count.get();
    assert!(first > 0);
    link.set_cursor(Some(3.))?;
    boxes(&mut ui)?;
    assert_eq!(count.get(), first);
    Ok(())
}

#[test]
fn narrow_legend_pages_and_rebuild_cancels_pending_click() -> Result {
    let mut ui = runtime()?;
    ui.set_viewport(Viewport::new(220., 320., 1.)?)?;
    let axis = PlotAxis::linear(0., 10.)?;
    let link = PlotLink::new(&ui, axis);
    let first = PlotSeries::line(PlotSeriesId::new(), [(5., 5.)])?;
    let last = PlotSeries::points(PlotSeriesId::new(), [(5., 5.)])?
        .style(PlotStyle::default().marker(PlotMarker::Circle))
        .annotate(label(5., 5.)?)?;
    let panel = || -> Result<Element> {
        Ok(Plot::new(&link, axis, [first.clone(), last.clone()])?
            .key("panel")
            .with_grow(1))
    };
    let root = ui.mount_tree(Row::new([panel()?]).key("row"))?;
    assert_eq!(boxes(&mut ui)?.len(), 1);
    let at = Point::new(110., 160.)?;
    Driver::new(&mut ui).pointer(at, PointerKind::Press(PointerButton::Primary))?;
    ui.reconcile_children(&root, vec![panel()?])?;
    let mut d = Driver::new(&mut ui);
    d.settle()?;
    d.pointer(at, PointerKind::Release(PointerButton::Primary))?;
    assert_eq!(link.cursor().get()?, None);
    d.click_at(at)?;
    assert_eq!(link.cursor().get()?, Some(5.));
    d.key(KeyCode::Tab)?;
    d.chord(
        KeyChord::new(
            CommandKey::Named(KeyCode::Tab),
            Modifiers {
                shift: true,
                ..Modifiers::default()
            },
        ),
        KeyCode::Tab,
    )?;
    d.key(KeyCode::Tab)?;
    d.key(KeyCode::Tab)?;
    d.click_at(Point::new(65., 24.)?)?;
    assert!(boxes(&mut ui)?.is_empty());
    let mut d = Driver::new(&mut ui);
    d.key(KeyCode::Tab)?;
    d.key(KeyCode::Space)?;
    assert!(boxes(&mut ui)?.is_empty());
    Ok(())
}

#[test]
fn legend_swatch_clears_focus_outline_when_hidden_and_visible() -> Result {
    let mut ui = runtime()?;
    let axis = PlotAxis::linear(0., 10.)?;
    let a = PlotSeries::line(PlotSeriesId::new(), [(1., 2.)])?;
    let b = PlotSeries::line(PlotSeriesId::new(), [(2., 3.)])?
        .label("Intervals")
        .style(PlotStyle::default().paint(Color::from_srgb8(255, 0, 0, 255)));
    let _root = ui.mount_tree(Plot::new(axis, axis, [a, b])?.key("legend"))?;
    let mut cpu = pert_ui::cpu::CpuRenderer::new();
    for scale in [1., 1.25, 2.] {
        ui.set_viewport(Viewport::new(704., 404., scale)?)?;
        let mut d = Driver::new(&mut ui);
        d.settle()?;
        // Click inside the second entry's left padding, then restore with Space.
        d.click_at(Point::new(185., 30.)?)?;
        for visible in [false, true] {
            if visible {
                Driver::new(&mut ui).key(KeyCode::Space)?;
            }
            let image = cpu.render(&ui.paint()?)?;
            let pixel = |x: usize, y: usize| {
                let i = ((y as f64 * scale) as usize * image.width() as usize
                    + (x as f64 * scale) as usize)
                    * 4;
                &image.pixels()[i..i + 3]
            };
            for x in 184..187 {
                assert_eq!(
                    pixel(x, 30),
                    pixel(x, 21),
                    "ring at {x}, scale {scale}, visible {visible}"
                );
            }
            assert_ne!(pixel(184, 30), pixel(188, 30));
            assert_eq!(pixel(197, 30) == [255, 0, 0], visible);
        }
    }
    Ok(())
}

/// A drag ends with the binding it started on, also when the next one cannot be
/// read.
#[test]
fn a_plot_rebound_to_another_runtime_releases_the_pointer() -> Result {
    let mut ui = runtime()?;
    let foreign = runtime()?;
    let axis = PlotAxis::linear(0., 10.)?;
    let line = || PlotSeries::line(PlotSeriesId::new(), [(1., 2.), (8., 4.)]);
    let data = ui.signal(PlotData::new([line()?])?);
    let other = foreign.signal(PlotData::new([line()?])?);
    let link = PlotLink::new(&ui, axis);
    let plot = |data: &Signal<PlotData>| Plot::bound(&link, axis, data.read_only()).key("plot");
    let root = ui.mount_tree(Row::new([plot(&data)]).key("row"))?;
    ui.flush(ui.now())?;
    Driver::new(&mut ui).pointer(
        Point::new(300., 200.)?,
        PointerKind::Press(PointerButton::Primary),
    )?;
    assert!(ui.interaction_state().pointer_captured);
    ui.reconcile_children(&root, vec![plot(&other)])?;
    assert_eq!(ui.flush(ui.now()), Err(RuntimeError::ForeignRuntime));
    assert!(!ui.interaction_state().pointer_captured);
    Ok(())
}
