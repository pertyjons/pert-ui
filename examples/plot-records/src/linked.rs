//! Two independent sample schedules plus a mixed logarithmic plot.
use super::failure;
use pert_ui::{Color, Gradient, Shadow, prelude::*};
use pert_ui_extras::plot::*;

fn framed(key: &str, label: &str, plot: Plot) -> Element {
    Container::new(plot.key(key).with_label(label))
        .border_role(ColorRole::PanelBorder)
        .padding(Length::from(2))
        .shadow(
            Shadow::new(Length::from(4)),
            Color::from_srgb8(6, 12, 24, 85),
        )
        .key(format!("{key}-frame"))
        .with_grow(1)
}

fn comparison(ui: &Runtime) -> Result<(Element, PlotLink), RuntimeError> {
    let time = PlotLink::new(ui, PlotAxis::linear(0., 60.)?);
    let ice = Gradient::linear(
        Point::default(),
        Point::new(1., 0.)?,
        [
            (0., Color::from_srgb8(101, 148, 255, 255)),
            (0.55, Color::from_srgb8(70, 219, 251, 255)),
            (1., Color::from_srgb8(111, 239, 199, 255)),
        ],
    )
    .map_err(failure)?;
    let sun = Gradient::radial(
        Point::new(0.5, 0.5)?,
        Size::new(0.55, 0.7)?,
        0.,
        [
            (0., Color::from_srgb8(255, 215, 104, 255)),
            (1., Color::from_srgb8(252, 118, 123, 255)),
        ],
    )
    .map_err(failure)?;
    let north = PlotSeries::line(
        PlotSeriesId::new(),
        [(0., 4.), (12., 7.), (30., 5.), (36., 9.), (60., 7.)],
    )
    .map_err(failure)?
    .label("North")
    .style(
        PlotStyle::default()
            .gradient(ice)
            .map_err(failure)?
            .width(Length::from(3))
            .shadow(
                Shadow::new(Length::from(5)),
                Color::from_srgb8(26, 185, 235, 130),
            ),
    )
    .annotate(
        PlotAnnotation::at(36., 9.)
            .map_err(failure)?
            .label("High")
            .value("9 °C"),
    )
    .map_err(failure)?;
    let south = PlotSeries::line_runs(
        PlotSeriesId::new(),
        [
            [(0., 8.), (8., 6.), (22., 4.)],
            [(34., 3.), (45., 6.), (60., 5.)],
        ],
    )
    .map_err(failure)?
    .label("South")
    .style(
        PlotStyle::default()
            .gradient(sun)
            .map_err(failure)?
            .width(Length::from(3))
            .shadow(
                Shadow::new(Length::from(2)).with_offset(Point::new(1., 3.)?),
                Color::from_srgb8(24, 8, 12, 160),
            ),
    )
    .annotate(
        PlotAnnotation::at(34., 3.)
            .map_err(failure)?
            .label("Low")
            .value("3 °C")
            .placement(PlotPlacement::Below),
    )
    .map_err(failure)?;
    let degrees = PlotAxis::linear(0., 12.)?;
    let instructions = "Temperature (°C) by minute   ·   Click to compare, drag to pan, pinch or Ctrl/Cmd + wheel to zoom, Home to reset";
    let content = Column::new([
        Label::new(instructions).key("instructions"),
        framed(
            "north",
            "North",
            Plot::new(&time, degrees, [north.clone()])
                .map_err(failure)?
                .legend(true),
        ),
        framed(
            "south",
            "South",
            Plot::new(&time, PlotAxis::linear(-2., 10.)?, [south.clone()])
                .map_err(failure)?
                .legend(true),
        ),
        framed(
            "both",
            "Both sensors",
            Plot::new(&time, degrees, [north, south]).map_err(failure)?,
        ),
    ]);
    Ok((content.key("comparison"), time))
}

fn frequency(ui: &Runtime) -> Result<(Element, PlotLink), RuntimeError> {
    let id = PlotSeriesId::new;
    let link = PlotLink::new(ui, PlotAxis::log(10., 10000.)?);
    let blue = Color::from_srgb8(35, 128, 220, 255);
    let shadow = Color::from_srgb8(0, 20, 60, 95);
    let fade = Gradient::linear(
        Point::new(0., 0.)?,
        Point::new(0., 1.)?,
        [
            (0., blue.with_alpha(0.55).map_err(failure)?),
            (1., blue.with_alpha(0.03).map_err(failure)?),
        ],
    )
    .map_err(failure)?;
    let points = [
        (10., -38.),
        (20., -22.),
        (50., -8.),
        (100., -3.),
        (240., -5.),
        (600., -14.),
        (1000., -9.),
        (2400., -17.),
        (6000., -35.),
        (10000., -48.),
    ];
    let spectrum = Gradient::linear(
        Point::default(),
        Point::new(1., 0.)?,
        [
            (0., Color::from_srgb8(117, 136, 255, 255)),
            (0.4, Color::from_srgb8(60, 221, 255, 255)),
            (1., Color::from_srgb8(94, 235, 185, 255)),
        ],
    )
    .map_err(failure)?;
    let bars = Gradient::linear(
        Point::new(0., 0.5)?,
        Point::new(0., 1.)?,
        [
            (0., Color::from_srgb8(219, 158, 255, 245)),
            (1., Color::from_srgb8(125, 94, 235, 172)),
        ],
    )
    .map_err(failure)?;
    let layers = [
        PlotSeries::area(id(), -60., [points])
            .map_err(failure)?
            .label("Energy")
            .style(PlotStyle::default().gradient(fade).map_err(failure)?),
        PlotSeries::band(id(), [points.map(|(x, y)| (x, y - 4., y + 4.))])
            .map_err(failure)?
            .label("Range")
            .style(PlotStyle::default().paint(blue.with_alpha(0.22).map_err(failure)?)),
        PlotSeries::bars(
            id(),
            -60.,
            [(12., 16., -44.), (220., 340., -32.), (3100., 4800., -40.)],
        )
        .map_err(failure)?
        .label("Intervals")
        .style(
            PlotStyle::default()
                .gradient(bars)
                .map_err(failure)?
                .shadow(
                    Shadow::new(Length::from(3)).with_offset(Point::new(3., 1.)?),
                    shadow,
                ),
        ),
        PlotSeries::horizontal(id(), -10.)
            .map_err(failure)?
            .label("Target")
            .style(
                PlotStyle::default()
                    .role(ColorRole::Muted)
                    .width(Length::from(1)),
            ),
        PlotSeries::line(id(), points)
            .map_err(failure)?
            .label("Response")
            .style(
                PlotStyle::default()
                    .gradient(spectrum)
                    .map_err(failure)?
                    .width(Length::from(3))
                    .shadow(
                        Shadow::new(Length::from(4)).with_offset(Point::new(0., 3.)?),
                        shadow,
                    ),
            )
            .annotate(
                PlotAnnotation::at(100., -3.)
                    .map_err(failure)?
                    .label("100 Hz")
                    .value("−3 dB")
                    .border(blue)
                    .shadow(Shadow::new(Length::from(5)), shadow),
            )
            .map_err(failure)?
            .annotate(
                PlotAnnotation::at(1000., -9.)
                    .map_err(failure)?
                    .label("1 kHz")
                    .value("−9 dB")
                    .placement(PlotPlacement::Right),
            )
            .map_err(failure)?,
        PlotSeries::points(id(), [(40., -13.), (700., -12.), (2800., -25.)])
            .map_err(failure)?
            .label("Events")
            .style(PlotStyle::default().role(ColorRole::Warning)),
    ];
    let plot = Plot::new(&link, PlotAxis::linear(-60., 10.)?, layers).map_err(failure)?;
    let help =
        "Frequency (Hz)   ·   Level (dB)   ·   Click a legend entry to hide or show its layer";
    let content = Column::new([
        Label::new(help).key("help"),
        framed("spectrum", "Frequency response", plot),
    ]);
    Ok((content.key("frequency"), link))
}

#[derive(Clone, Copy)]
pub(super) enum View {
    Comparison,
    Frequency,
}

fn mount(ui: &mut Runtime, view: View) -> Result<(WidgetId, PlotLink), RuntimeError> {
    let (content, link) = match view {
        View::Comparison => comparison(ui)?,
        View::Frequency => frequency(ui)?,
    };
    let root = ui.mount_tree(
        Container::new(content)
            .padding(Length::from(16))
            .key("root"),
    )?;
    Ok((root, link))
}

/// Clicks, zooms and resets the plot `key` without a window.
fn session(view: View, key: &str) -> Result<(), Box<dyn std::error::Error>> {
    use pert_ui::testing::*;
    let mut ui = crate::noto_runtime()?;
    ui.set_viewport(Viewport::new(960., 820., 1.25)?)?;
    let (root, link) = mount(&mut ui, view)?;
    Driver::new(&mut ui).settle()?;

    let chart = ui.find_descendant(&root, key)?.ok_or("Missing plot")?;
    let bounds = ui.bounds(&chart)?.ok_or("Missing bounds")?;
    assert!(bounds.height() > 160.);
    let at = bounds.center();
    assert!(!ui.paint()?.gradients().is_empty());
    let mut driver = Driver::new(&mut ui);
    driver.click_at(at)?;
    assert!(link.cursor().get()?.is_some());
    driver.pointer(at, PointerKind::Pinch(Magnification::new(2.)?))?;
    assert_ne!(link.window().get()?, link.limits());
    ui.paint()?;
    Driver::new(&mut ui).key(KeyCode::Home)?;
    assert_eq!(link.window().get()?, link.limits());
    Ok(())
}

pub(super) fn run(view: View, headless: bool) -> Result<(), Box<dyn std::error::Error>> {
    let (title, key) = match view {
        View::Comparison => ("Linked measurements", "north"),
        View::Frequency => ("Frequency response", "spectrum"),
    };
    if headless {
        session(view, key)
    } else {
        App::new(title, move |ui| Ok(mount(ui, view)?))
            .size(Size::from([960, 820]))?
            .run()?;
        Ok(())
    }
}
