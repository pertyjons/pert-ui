//! Structural `PaintPart` attribution across `pert-ui-extras` controls.
use pert_ui::*;
use pert_ui_extras::*;
use std::num::NonZeroU32;
use std::time::Duration;

type Outcome = Result<(), Box<dyn std::error::Error>>;

#[cfg(any(feature = "plot", feature = "document"))]
const FRAME: Option<PaintPart> = Some(PaintPart::Frame);
const TRACK: Option<PaintPart> = Some(PaintPart::Track);
const FILL: Option<PaintPart> = Some(PaintPart::Fill);
const HANDLE: Option<PaintPart> = Some(PaintPart::Handle);

fn parts(ui: &mut Runtime, key: &str) -> Result<Vec<Option<PaintPart>>, DrawError> {
    ui.flush(ui.now())?;
    let (scene, origins) = ui.paint_attributed()?;
    assert_eq!(scene, ui.paint()?);
    let id = ui
        .inspect()
        .components
        .into_iter()
        .find(|c| c.key == key)
        .unwrap()
        .id;
    let parts = origins
        .runs()
        .iter()
        .filter(|run| run.component_id == id)
        .flat_map(|run| std::iter::repeat_n(run.part, run.count as usize))
        .collect();
    Ok(parts)
}

fn marked(ui: &mut Runtime, key: &str) -> Result<Vec<Option<PaintPart>>, DrawError> {
    Ok(parts(ui, key)?
        .into_iter()
        .filter(Option::is_some)
        .collect())
}

#[test]
fn fader_knob_range_slider_and_gauge_mark_their_parts() -> Outcome {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(400.0, 400.0, 1.0)?)?;
    let (gain, gain_host) = ui.parameter(
        ParameterId::new(1, 1, "gain")?,
        ParameterSpec::new("Gain", 0.0, 1.0, 0.5)?,
    )?;
    let range = ui.signal(SliderRange::stepped(0, 100, 20, 60, NonZeroU32::MIN)?);
    let range_slider = RangeSlider::new(&ui, range, "Range")?;

    let config = SeriesConfig::new(Capacity::new(8)?);
    let (mut producer, input) = series_bridge(config);
    let source = ui.series_source(input, Delivery::Polled);
    let scale = ParameterSpec::new("Temp", 0.0, 100.0, 50.0)?;

    ui.mount_tree(
        Column::new([
            Row::new([
                Fader::new(gain.clone()).key("fader"),
                Knob::new(gain.clone())
                    .variant(KnobVariant::Orbit)
                    .key("knob_orbit"),
                Knob::new(gain.clone())
                    .variant(KnobVariant::Bakelite)
                    .key("knob_bakelite"),
                Knob::new(gain)
                    .variant(KnobVariant::Diode)
                    .key("knob_diode"),
            ])
            .key("row"),
            range_slider.key("range"),
            Gauge::new(source.clone(), scale.clone()).key("gauge_linear"),
            Gauge::new(source, scale)
                .style(GaugeStyle::Dial)
                .key("gauge_dial"),
        ])
        .key("root"),
    )?;
    ui.flush(Duration::ZERO)?;
    while ui.next_deadline() == Some(Duration::ZERO) {
        ui.flush(Duration::ZERO)?;
    }
    let unmarked_before: Vec<usize> = ["gauge_linear", "gauge_dial"]
        .into_iter()
        .map(|key| {
            Ok::<_, DrawError>(
                parts(&mut ui, key)?
                    .into_iter()
                    .filter(Option::is_none)
                    .count(),
            )
        })
        .collect::<Result<_, _>>()?;

    let _ = producer.publish(50.0_f32, Timestamp::new(1));
    ui.flush(Duration::from_millis(20))?;

    assert_eq!(marked(&mut ui, "fader")?, [TRACK, FILL, HANDLE]);
    assert_eq!(marked(&mut ui, "range")?, [TRACK, FILL, HANDLE, HANDLE]);
    assert_eq!(
        marked(&mut ui, "knob_orbit")?,
        [HANDLE, HANDLE, TRACK, FILL, HANDLE]
    );
    for key in ["knob_bakelite", "knob_diode"] {
        let parts = marked(&mut ui, key)?;
        assert!(
            parts.contains(&HANDLE) && parts.contains(&TRACK) && parts.contains(&FILL),
            "{key}"
        );
    }
    for (key, before) in ["gauge_linear", "gauge_dial"]
        .into_iter()
        .zip(unmarked_before)
    {
        let all = parts(&mut ui, key)?;
        assert_eq!(
            all.iter()
                .copied()
                .filter(Option::is_some)
                .collect::<Vec<_>>(),
            [TRACK],
            "{key}"
        );
        let unmarked_after = all.iter().filter(|part| part.is_none()).count();
        assert!(
            unmarked_after > before,
            "{key}: live needle should add unmarked commands ({before} -> {unmarked_after})"
        );
    }

    // At the origin, Orbit omits the empty fill arc while keeping its track and handles.
    gain_host.write_base(0.0)?;
    assert_eq!(
        marked(&mut ui, "knob_orbit")?,
        [HANDLE, HANDLE, TRACK, HANDLE]
    );
    Ok(())
}

#[cfg(feature = "plot")]
#[test]
fn plot_marks_its_data_frame_and_annotation_box() -> Outcome {
    use pert_ui_extras::plot::{
        Plot, PlotAnnotation, PlotAxis, PlotData, PlotLink, PlotSeries, PlotSeriesId,
    };

    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(300.0, 200.0, 1.0)?)?;
    let series = PlotSeries::line(PlotSeriesId::new(), [(0.0, 0.0), (1.0, 1.0)])?;
    let data = ui.signal(PlotData::new([series])?);
    let axis = PlotAxis::linear(0.0, 1.0)?;
    let link = PlotLink::new(&ui, axis);
    let annotation = PlotAnnotation::at(0.5, 0.5)?.label("Mid");
    ui.mount_tree(
        Plot::bound(&link, axis, data.read_only())
            .annotation(annotation)
            .key("plot"),
    )?;
    assert_eq!(marked(&mut ui, "plot")?, [FRAME, FRAME]);
    Ok(())
}

#[cfg(feature = "document")]
#[test]
fn document_marks_its_line_number_margin_and_scrollbar_handle() -> Outcome {
    use pert_ui_extras::document::{Document, TextDocument};

    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(240.0, 80.0, 1.0)?)?;
    let lines = (1..=40)
        .map(|i| format!("Line {i}"))
        .collect::<Vec<_>>()
        .join("\n");
    let doc = TextDocument::new(&lines)?;
    ui.mount_tree(Document::view(doc).line_numbers(true).key("doc"))?;
    assert_eq!(marked(&mut ui, "doc")?, [FRAME, HANDLE]);
    Ok(())
}
