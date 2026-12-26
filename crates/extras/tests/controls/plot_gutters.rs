//! Gutters fitted to what a plot shows, and the cursor's readout.
use pert_ui::{testing::Driver, *};
use pert_ui_extras::plot::*;
use std::{cell::RefCell, rc::Rc};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

fn runtime(width: f32, height: f32, scale: f64) -> Result<Runtime> {
    let ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(width, height, scale)?)?;
    Ok(ui)
}
fn axis() -> PlotAxis {
    PlotAxis::linear(0., 10.).unwrap()
}
fn diagonal() -> PlotSeries {
    PlotSeries::line(PlotSeriesId::new(), [(0., 0.), (10., 10.)]).unwrap()
}
fn bare() -> PlotAxisStyle {
    PlotAxisStyle::default().ticks(false).grid(false)
}
/// Data alone.
fn data_only(x: impl Into<PlotX>) -> Plot {
    Plot::new(x, axis(), [diagonal()])
        .unwrap()
        .x_style(bare())
        .y_style(bare())
        .legend(false)
        .readout(false)
        .fit_gutters(true)
}

/// What a plot drew: its data rectangle, the lines on it and its texts.
struct Drawn {
    area: [f32; 4],
    lines: Vec<[f32; 4]>,
    texts: Vec<Rect>,
    scene: DisplayList,
}
fn draw(ui: &mut Runtime) -> Result<Drawn> {
    ui.flush(ui.now())?;
    let scene = ui.paint()?;
    let mut fills = scene.commands().iter().filter_map(|c| match c {
        DrawCommand::FillRect { rect, .. } => Some(rect.values()),
        _ => None,
    });
    let area = fills.next().ok_or("no data rectangle")?;
    let lines = fills.collect();
    let texts = scene.commands().iter().filter_map(|c| match c {
        DrawCommand::DrawMask { rect, .. } => Some(*rect),
        _ => None,
    });
    let texts = texts.collect();
    Ok(Drawn {
        area,
        lines,
        texts,
        scene,
    })
}
fn mounted(plot: Plot, width: f32, height: f32) -> Result<Drawn> {
    let mut ui = runtime(width, height, 1.)?;
    let _root = ui.mount_tree(plot.key("plot"))?;
    draw(&mut ui)
}

#[test]
fn data_alone_covers_the_plot() -> Result {
    let drawn = mounted(data_only(axis()), 500., 160.)?;
    assert_eq!(drawn.area, [0., 0., 500., 160.]);
    assert!(drawn.lines.is_empty() && drawn.texts.is_empty());
    let [line] = drawn.scene.vectors() else {
        return Err("one line".into());
    };
    assert_eq!(
        line.path().elements(),
        [
            PathElement::Move(Point::new(0., 160.)?),
            PathElement::Line(Point::new(500., 0.)?),
        ]
    );

    // The allocation is half open: 499 is the last whole pixel.
    let mut ui = runtime(500., 160., 1.)?;
    let link = PlotLink::new(&ui, axis());
    let _root = ui.mount_tree(data_only(&link).key("plot"))?;
    ui.flush(ui.now())?;
    for (x, y, expected) in [(0., 80., 0.), (499., 80., 9.98), (499., 2., 10.)] {
        Driver::new(&mut ui).click_at(Point::new(x, y)?)?;
        let cursor = link.cursor().get()?.ok_or("cursor")?;
        assert!((cursor - expected).abs() < 1e-9, "{x}, {y}: {cursor}");
    }
    Ok(())
}

#[test]
fn each_side_reserves_only_what_it_shows() -> Result {
    let ticks = || PlotAxisStyle::default().grid(false);
    let check = |plot: Plot, [left, top, bottom]: [f32; 3]| -> Result {
        let drawn = mounted(plot, 400., 300.)?;
        assert_eq!(
            drawn.area,
            [left, top, 400. - left, 300. - top - bottom],
            "{left}, {top}, {bottom}"
        );
        Ok(())
    };
    let plot = || data_only(axis());
    check(plot(), [0., 0., 0.])?;
    check(plot().legend(true), [0., 52., 0.])?;
    check(plot().y_style(ticks()), [52., 0., 0.])?;
    check(plot().y_style(bare().title("Y")), [24., 0., 0.])?;
    check(
        plot().y_style(bare().extra_gutter(Length::from(9))),
        [9., 0., 0.],
    )?;
    check(plot().x_style(ticks()), [0., 0., 27.])?;
    check(plot().readout(true), [0., 0., 25.])?;
    check(plot().x_style(bare().title("X")), [0., 0., 24.])?;
    check(
        plot().x_style(bare().extra_gutter(Length::from(9))),
        [0., 0., 9.],
    )?;
    let all = plot()
        .x_style(ticks().title("X"))
        .y_style(ticks().title("Y"))
        .legend(true)
        .readout(true);
    check(all, [76., 52., 76.])?;

    // The default keeps every gutter, whatever is shown.
    let fixed = mounted(plot().fit_gutters(false), 400., 300.)?;
    assert_eq!(fixed.area, [52., 52., 296., 196.]);
    Ok(())
}

#[test]
fn a_low_sidebar_plot_keeps_its_labels_and_most_of_its_height() -> Result {
    let seconds = || PlotAxisStyle::default().format(|x| format!("{x} s"));
    for (readout, height) in [(true, 58.), (false, 83.)] {
        let time = PlotAxis::linear(0., 2.)?;
        let curve = PlotSeries::line(PlotSeriesId::new(), [(0., 0.), (2., 9.)])?;
        let plot = Plot::new(time, axis(), [curve])?
            .x_style(seconds())
            .y_style(bare())
            .legend(false)
            .readout(readout)
            .fit_gutters(true);
        let drawn = mounted(plot, 300., 110.)?;
        assert_eq!(drawn.area, [0., 0., 300., height]);
        let left = drawn.texts.iter().map(|r| r.x()).fold(300., f32::min);
        let right = drawn.texts.iter().map(|r| r.x() + r.width());
        let right = right.fold(0., f32::max);
        assert!((0. ..12.).contains(&left), "first label at {left}");
        assert!((288. ..=300.).contains(&right), "last label to {right}");
    }
    Ok(())
}

#[test]
fn labels_stay_beside_the_data_and_apart() -> Result {
    let long = || PlotAxisStyle::default().format(|x| format!("{x} units"));
    let short = PlotAxisStyle::default;
    let log = PlotAxis::log(1., 100_000.)?;
    for body in [13_u16, 20] {
        for (x, width) in [(axis(), 400.), (log, 170.), (axis(), 70.)] {
            for style in [short, long] {
                let mut ui = runtime(width, 200., 1.25)?;
                let metrics = ui
                    .theme()
                    .metrics(Density::Standard)?
                    .with_metric(MetricRole::BodySize, body.into())?;
                ui.theme().set_metrics(Density::Standard, metrics)?;
                let series = PlotSeries::line(PlotSeriesId::new(), [(1., 1.), (9., 9.)])?;
                let plot = Plot::new(x, axis(), [series])?
                    .x_style(style())
                    .legend(false)
                    .fit_gutters(true);
                let _root = ui.mount_tree(plot.key("plot"))?;
                let drawn = draw(&mut ui)?;
                let [ax, ay, aw, ah] = drawn.area;
                // Ink may reach a pixel past the measured text.
                let (beside, below): (Vec<Rect>, Vec<Rect>) =
                    drawn.texts.iter().partition(|r| r.x() + r.width() < ax);
                assert!(!beside.is_empty());
                for r in &beside {
                    assert!(r.y() >= ay - 1. && r.y() + r.height() <= ay + ah + 1.);
                }
                for r in &below {
                    assert!(r.y() >= ay + ah, "{r:?}");
                    assert!(r.x() >= ax - 1. && r.x() + r.width() <= ax + aw + 1.);
                }
                for texts in [&beside, &below] {
                    for (i, a) in texts.iter().enumerate() {
                        assert!(texts[i + 1..].iter().all(|b| !a.intersects(*b)));
                    }
                }
            }
        }
    }
    Ok(())
}

#[test]
fn lines_at_the_ends_of_an_axis_stay_inside() -> Result {
    let grid = || PlotAxisStyle::default().ticks(false);
    for scale in [1., 1.25, 1.5] {
        let mut ui = runtime(500., 160., scale)?;
        let link = PlotLink::new(&ui, axis());
        let plot = data_only(&link).x_style(grid()).y_style(grid());
        let _root = ui.mount_tree(plot.key("plot"))?;
        let inside = |[x, y, w, h]: [f32; 4]| {
            w > 0.5 && h > 0.5 && x >= 0. && y >= 0. && x + w <= 500.01 && y + h <= 160.01
        };
        let drawn = draw(&mut ui)?;
        let rules = drawn.lines.len();
        assert!(drawn.lines.iter().copied().all(inside), "{scale}");
        let near = |a: f32, b: f32| (a - b).abs() < 1.6;
        let vertical = |edge: f32| drawn.lines.iter().any(|l| l[2] < 2. && near(l[0], edge));
        let horizontal = |edge: f32| drawn.lines.iter().any(|l| l[3] < 2. && near(l[1], edge));
        assert!(vertical(0.) && vertical(499.) && horizontal(0.) && horizontal(159.));

        let mut previous = -1.;
        for x in [0., 5., 9.992, 10.] {
            link.set_cursor(Some(x))?;
            let drawn = draw(&mut ui)?;
            assert_eq!(drawn.lines.len(), rules + 1, "{x} at {scale}");
            let cursor = *drawn.lines.last().ok_or("cursor")?;
            assert!(inside(cursor), "{x} at {scale}: {cursor:?}");
            assert!(cursor[0] >= previous, "the cursor never moves back");
            previous = cursor[0];
        }
        // Drawn last but for the text, so the ink is there to see.
        let image = cpu::CpuRenderer::new().render(&ui.paint()?)?;
        let at = |x: u32, y: u32| {
            let i = (y as usize * image.width() as usize + x as usize) * 4;
            image.pixels()[i..i + 4].to_vec()
        };
        let row = (100. * scale) as u32;
        assert_ne!(
            at(image.width() - 1, row),
            at(image.width() - 8, row),
            "{scale}"
        );
    }
    Ok(())
}

#[test]
fn a_data_rectangle_below_a_pixel_still_draws() -> Result {
    let mut ui = runtime(52.5, 80., 1.)?;
    let link = PlotLink::new(&ui, axis());
    let plot = data_only(&link).y_style(PlotAxisStyle::default());
    let _root = ui.mount_tree(plot.key("plot"))?;
    let without = draw(&mut ui)?.lines.len();
    link.set_cursor(Some(10.))?;
    let drawn = draw(&mut ui)?;
    assert_eq!(drawn.area, [52., 0., 0.5, 80.]);
    assert_eq!(drawn.lines.len(), without + 1, "the cursor's line");
    for [x, _, w, _] in drawn.lines {
        assert!(x >= 52. && x + w <= 52.5);
    }
    Ok(())
}

#[test]
fn the_readout_can_be_hidden_and_never_moves_the_data() -> Result {
    for fit in [false, true] {
        let mut areas = Vec::new();
        for readout in [true, false] {
            let mut ui = runtime(400., 300., 1.)?;
            let link = PlotLink::new(&ui, axis());
            let plot = data_only(&link).readout(readout).fit_gutters(fit);
            let _root = ui.mount_tree(plot.key("plot"))?;
            let without = draw(&mut ui)?;
            link.set_cursor(Some(5.))?;
            let with = draw(&mut ui)?;
            assert_eq!(with.area, without.area);
            assert_eq!(with.lines.len(), without.lines.len() + 1, "cursor line");
            assert_eq!(with.texts.len(), usize::from(readout));
            for text in &with.texts {
                assert!(text.y() >= with.area[1] + with.area[3]);
                assert!(text.y() + text.height() <= 300.);
            }
            areas.push(with.area);
        }
        assert_eq!(areas[0] == areas[1], !fit);
    }
    Ok(())
}

#[test]
fn a_fitted_gutter_still_moves_one_axis() -> Result {
    let views = Rc::new(RefCell::new(Vec::new()));
    let mut ui = runtime(400., 300., 1.)?;
    let log = views.clone();
    let plot = Plot::new(axis(), axis(), [diagonal()])?
        .fit_gutters(true)
        .on_event(move |_, event| {
            if let PlotEvent::View(x, y) = event {
                log.borrow_mut().push((x, y));
            }
            Ok(())
        });
    let _root = ui.mount_tree(plot.key("plot"))?;
    let mut driver = Driver::new(&mut ui);
    driver.settle()?;
    driver.key(KeyCode::Tab)?;
    driver.key(KeyCode::Equal)?;
    let last = |views: &Rc<RefCell<Vec<(PlotAxis, PlotAxis)>>>| views.borrow().last().copied();
    let start = last(&views).ok_or("zoomed")?;
    driver.drag(Point::new(20., 100.)?, Point::new(20., 130.)?)?;
    let beside = last(&views).ok_or("moved")?;
    assert!(beside.0 == start.0 && beside.1 != start.1);
    driver.drag(Point::new(200., 270.)?, Point::new(230., 270.)?)?;
    let below = last(&views).ok_or("moved")?;
    assert!(below.0 != beside.0 && below.1 == beside.1);
    Ok(())
}
