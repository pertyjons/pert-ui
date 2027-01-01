//! One parameter edited through knobs, sliders, faders and fields.
use super::wheel;
use crate::card::{Beside, Sheet};
use crate::gallery::{intro, label, page, section};
use pert_ui::component::*;
use pert_ui::parameter::*;
use pert_ui::prelude::*;
use pert_ui_extras::{ArcOrigin, Fader, FaderOrigin, Knob, KnobVariant};
use std::rc::Rc;

/// One lane in the shared parameter diagram. A missing preview has no
/// marker. The amount's default anchors the fill on every lane.
struct AmountLane {
    source: ReadSignal<Option<f32>>,
    spec: ParameterSpec<f32>,
    role: ColorRole,
    position: Option<f32>,
    origin: f32,
}

impl Component for AmountLane {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.position = cx
            .read_paint(&self.source)?
            .map(|v| self.spec.normalize(&v).map(NormalizedValue::get))
            .transpose()?;
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(space.width().unwrap_or(180.), 20.)?)
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let w = p.size().width();
        if w <= 12. {
            return Ok(());
        }
        let x = |v: f32| 6. + v * (w - 12.);
        let y = p.size().height() / 2.;
        let muted = p.color(ColorRole::Muted);
        p.fill_rect(
            Rect::new(6., y - 2., w - 12., 4.)?,
            muted.scale_alpha(0.18)?,
        );
        let start = x(self.origin);
        p.fill_rect(Rect::new(start - 0.5, y - 7., 1., 14.)?, muted);
        if let Some(position) = self.position {
            let end = x(position);
            let ink = p.color(self.role);
            if (end - start).abs() >= 1. {
                let ramp = pert_ui::Gradient::linear(
                    Point::new(start, y)?,
                    Point::new(end, y)?,
                    [(0., ink.scale_alpha(0.32)?), (1., ink)],
                )?;
                p.fill_rect(
                    Rect::new(start.min(end), y - 3., (end - start).abs(), 6.)?,
                    ramp,
                );
            }
            p.fill_ellipse(Rect::new(end - 5., y - 5., 10., 10.)?, ink)?;
        }
        Ok(())
    }
}

fn amount_diagram(parameter: &Parameter<f32>) -> Result<Element, crate::GalleryError> {
    let spec = parameter.spec()?;
    let origin = spec.normalize(&spec.default_value())?.get();
    let snapshot = parameter.snapshot();
    let mut cells = Vec::new();
    for (name, role, source) in [
        ("Base", ColorRole::Primary, snapshot.map(|v| Some(v.base))?),
        ("Preview", ColorRole::Warning, snapshot.map(|v| v.preview)?),
        (
            "Effective",
            ColorRole::Success,
            snapshot.map(|v| Some(v.effective))?,
        ),
    ] {
        let key = name.to_ascii_lowercase();
        let value = source.map(|v| v.map_or_else(|| "—".to_owned(), |v| format!("{v:.1}%")))?;
        cells.push(
            Label::new(name)
                .style(TextStyle::Caption)
                .key(format!("amount-{key}-label")),
        );
        cells.push(
            AmountLane {
                source,
                spec: spec.clone(),
                role,
                position: None,
                origin,
            }
            .key(format!("amount-{key}-track")),
        );
        cells.push(
            Label::new(value)
                .style(TextStyle::MonospaceCaption)
                .key(format!("amount-{key}-value")),
        );
    }
    Ok(Grid::new(
        [
            Track::CONTENT,
            Track::weighted(1.)?,
            Track::fixed(72.into()),
        ],
        cells,
    )?
    .gap(MetricRole::ItemGap)
    .key("amount-diagram"))
}

fn parameter_editor(
    parameter: &Parameter<f32>,
    status: &Signal<String>,
) -> Result<Wrap, RuntimeError> {
    let step = |title: &str, delta: f32| {
        let parameter = parameter.clone();
        let status = status.clone();
        Button::new(title, move |cx| {
            let result = (|| -> Result<EditOutcome<f32>, RuntimeError> {
                let snapshot = parameter.snapshot().get()?;
                let edit = parameter.begin_edit(cx, snapshot.revision)?;
                let spec = parameter.spec()?;
                let value = (snapshot.base + delta).clamp(spec.minimum(), spec.maximum());
                edit.update(value)?;
                edit.commit(value)
            })();
            status.set(match result {
                Ok(outcome) => format!("{outcome:?}"),
                Err(error) => format!("Edit rejected: {error}"),
            })
        })
    };
    let readout = Label::new(parameter.snapshot().map(|value| match value.preview {
        Some(preview) => format!(
            "Saved {:.2}, previewing {preview:.2}, in effect {:.2}",
            value.base, value.effective
        ),
        None => format!("Saved {:.2}, in effect {:.2}", value.base, value.effective),
    })?)
    .style(TextStyle::Monospace);
    Ok(Wrap::new([
        step("Decrease", -5.0).key("decrease"),
        step("Increase", 5.0).key("increase"),
        readout.key("readout"),
    ]))
}

pub(crate) fn input(
    ui: &mut Runtime,
    id: ParameterId,
    spec: ParameterSpec<f32>,
    status: &Signal<String>,
) -> Result<Element, crate::GalleryError> {
    let editable_spec = spec.clone();
    let (parameter, host) = ui.parameter(id, spec)?;
    let host = Rc::new(host);
    let mut editors = Vec::new();
    for editor in 0..2 {
        editors.push(section(
            &format!("editor-{editor}"),
            &format!("Shared parameter editor {}", editor + 1),
            [parameter_editor(&parameter, status)?.key("controls")],
        ));
    }
    let preview = parameter.clone();
    let preview_status = status.clone();
    editors.push(Element::new(
        "cancel-preview",
        Button::new("Preview +20, then cancel", move |cx| {
            let result = (|| -> Result<EditOutcome<f32>, RuntimeError> {
                let current = preview.snapshot().get()?;
                let edit = preview.begin_edit(cx, current.revision)?;
                let spec = preview.spec()?;
                edit.update((current.base + 20.0).clamp(spec.minimum(), spec.maximum()))?;
                edit.cancel()
            })();
            preview_status.set(format!("Preview/cancel result: {result:?}"))
        }),
    ));
    let overlay = ui.signal(false);
    let readonly = ui.signal(false);
    let overlay_writer = overlay.clone();
    let overlay_host = host.clone();
    let overlay_status = status.clone();
    let overlay_button = Element::new(
        "toggle-effective",
        Button::new("Toggle overlay at 25%", move |_| {
            let next = !overlay_writer.get()?;
            let result = overlay_host.set_effective(next.then_some(25.0));
            if result.is_ok() {
                overlay_writer.set(next)?;
            }
            overlay_status.set(format!("Effective overlay: {result:?}"))
        }),
    );
    let overlay_label =
        Element::new(
            "effective-status",
            Label::new(overlay.map(|value| {
                format!("Effective overlay: {}", if *value { "25%" } else { "off" })
            })?),
        );
    let readonly_writer = readonly.clone();
    let readonly_host = host.clone();
    let readonly_status = status.clone();
    editors.push(Element::new(
        "toggle-readonly",
        Button::new("Toggle parameter read-only", move |_| {
            let next = !readonly_writer.get()?;
            let spec = if next {
                editable_spec.clone().read_only()
            } else {
                editable_spec.clone()
            };
            let result = readonly_host.replace_spec(spec);
            if result.is_ok() {
                readonly_writer.set(next)?;
            }
            readonly_status.set(format!("Parameter metadata: {result:?}"))
        }),
    ));
    editors.push(Element::new(
        "readonly-status",
        Label::new(
            readonly
                .map(|value| format!("Read-only: {value}. Rejected edits appear in the footer."))?,
        ),
    ));
    let dial = |name: &'static str, key: &'static str, knob: Knob| {
        Element::new(
            name,
            Column::new([
                Element::new("name", Label::new(name).style(TextStyle::Micro)),
                Element::new(key, knob),
            ]),
        )
    };
    let knobs = Element::new(
        "knobs",
        Wrap::new([
            dial(
                "Bakelite",
                "knob",
                Knob::new(parameter.clone())
                    .diameter(Length::from(86))
                    .show_value(true)
                    .unit("%"),
            ),
            dial(
                "Orbit",
                "knob-centered",
                Knob::new(parameter.clone())
                    .diameter(Length::from(86))
                    .variant(KnobVariant::Orbit)
                    .show_effective(true)
                    .markers([
                        parameter.spec()?.normalize(&0.0)?,
                        parameter.spec()?.normalize(&50.0)?,
                    ])
                    .arc_origin(ArcOrigin::Default)
                    .show_value(true)
                    .unit("%"),
            ),
            // A readout formatted by the application: one decimal, an
            // explicit sign and a unit, in a slot reserved by the width hint.
            dial(
                "Diode",
                "knob-formatted",
                Knob::new(parameter.clone())
                    .diameter(Length::from(86))
                    .variant(KnobVariant::Diode)
                    .style(TextStyle::MonospaceCaption)
                    .show_value(true)
                    .format(
                        NumberFormat::new(
                            "+100.0 %",
                            |value: f32| format!("{value:+.1}"),
                            |text| {
                                text.trim()
                                    .parse()
                                    .map_err(|_| NumberInputError::InvalidNumber)
                            },
                        )
                        .unit(|_| "%".into()),
                    ),
            ),
            Column::new([
                Label::new("Vertical")
                    .style(TextStyle::Micro)
                    .key("vertical-label"),
                Slider::new(parameter.clone())
                    .orientation(Orientation::Vertical)
                    .show_value(true)
                    .unit("%")
                    .key("vertical-slider"),
            ])
            .key("vertical"),
        ]),
    );

    let faders = fader_row(ui, parameter.clone())?;
    let stepped = stepped_knobs(ui, status)?;
    let reset_status = status.clone();
    editors.push(Element::new(
        "host-reset",
        Button::new("Host reset to zero", move |_| {
            let result = host.write_base(0.0);
            reset_status.set(format!("Host reset: {result:?}"))
        }),
    ));
    Ok(page([
        crate::pages::bench::dial(ui)?,
        section(
            "parameter-controls",
            "One parameter, three readings",
            [
                intro(
                    "try-knobs",
                    "Drag a knob or slider. Base is the saved value. Preview follows the \
                     drag until you release or press Escape. Turn on the overlay to hold \
                     Effective at 25% while you edit.",
                ),
                Beside::new(
                    knobs,
                    380.,
                    Sheet::new([
                        Slider::new(parameter.clone())
                            .show_value(true)
                            .unit("%")
                            .key("slider"),
                        amount_diagram(&parameter)?,
                        Wrap::new([overlay_button, overlay_label]).key("overlay"),
                    ])
                    .gap(MetricRole::ItemGap)
                    .key("readings"),
                    350.,
                )
                .key("amount-view"),
                Element::new(
                    "knob-help",
                    Collapsible::new(
                        "How these controls differ",
                        label(
                            "details",
                            "Orbit fills its arc from the default and marks zero and 50%. Diode \
                             shows a signed percentage. Focus a control and use the arrows to \
                             step, hold Shift for finer movement, press Escape during a drag to \
                             cancel, or press Backspace to reset.",
                        ),
                    ),
                ),
            ],
        ),
        section(
            "faders",
            "Vertical faders",
            [
                label(
                    "try-faders",
                    "Drag A to move the knobs above. The other faders are independent. \
                     Double-click to reset each to its own default. The marks indicate zero \
                     and 50%.",
                ),
                faders,
            ],
        ),
        working_range(ui)?,
        typed_range(ui)?,
        price_filter(ui)?,
        wheel::trial(ui)?,
        stepped,
        section(
            "parameters",
            "One parameter, multiple editing views",
            std::iter::once(intro(
                "help",
                "Increase one editor and watch the other follow. Compare cancelling a \
                 preview, denying edits and resetting the value from the host.",
            ))
            .chain(editors),
        ),
    ]))
}

fn price_filter(ui: &Runtime) -> Result<Element, crate::GalleryError> {
    use pert_ui_extras::{RangeSlider, SliderRange};
    use std::num::NonZeroU32;
    let price =
        ui.signal(SliderRange::stepped(0, 100, 20, 60, NonZeroU32::MIN)?.with_minimum_gap(5.)?);
    let amount =
        NumberFormat::localized_decimal(pert_ui::NumberLocale::default(), Some(2), "100.00");
    let dollars = move |r: &SliderRange| {
        format!(
            "${} – ${}",
            amount.display_text(r.start()),
            amount.display_text(r.end())
        )
    };
    let status = price.map(dollars.clone())?;
    Ok(section(
        "price-filter",
        "Price interval",
        [
            label(
                "price-help",
                "Drag either handle or the selection. Space switches ends. Use arrows to step or Shift to move both. Escape cancels. The minimum gap is 5.",
            ),
            Wrap::new([
                RangeSlider::new(ui, price.clone(), "Price")?
                    .format(dollars)
                    .key("price-range"),
                Label::new(status).key("price-status"),
                Button::new("Reset price", move |_| {
                    let reset = price.get()?.with_endpoints(20., 60.)?;
                    price.set(reset)
                })
                .key("price-reset"),
            ])
            .key("price-row"),
        ],
    ))
}

fn typed_range(ui: &mut Runtime) -> Result<Element, crate::GalleryError> {
    let (amount, host) = ui.parameter(
        ParameterId::new(2, 107, "typed-amount")?,
        ParameterSpec::new("Amount", 20., 100., 50.)?,
    )?;
    let wider = ParameterSpec::new("Amount", 10., 100., 50.)?;
    let field = InlineDecimal::for_parameter(amount.clone())
        .label("Amount")
        .on_range_request(move |_, value| {
            if (10.0..20.0).contains(&value) {
                host.replace_spec(wider.clone())?;
            }
            Ok(())
        })?;
    Ok(section(
        "typed-range",
        "Expand the range by typing",
        [
            label(
                "typed-help",
                "The slider starts at 20–100. Type 10 in Amount and press Enter to extend both controls to 10–100. Smaller values are refused. Escape cancels the draft.",
            ),
            Wrap::new([
                field.key("typed-field"),
                Slider::new(amount).show_value(true).key("typed-slider"),
            ])
            .key("typed-row"),
        ],
    ))
}

fn working_range(ui: &mut Runtime) -> Result<Element, crate::GalleryError> {
    let spec = ParameterSpec::new("Speed", 0., 120., 60.)?;
    let (speed, host) = ui.parameter(ParameterId::new(2, 106, "working-speed")?, spec.clone())?;
    ui.keep_alive(host);
    let status = speed.snapshot().map(|s| {
        let v = *s.preview_or_base();
        let state = if v > 100. {
            "Above working range"
        } else {
            "Within working range"
        };
        format!("{state} · {v:.2}")
    })?;
    Ok(section(
        "working-range",
        "Working range",
        [
            label(
                "working-help",
                "The inner arc marks 0–100 on a 0–120 scale. Enter 110 and press Enter, then drag the dial. Try 121 to see validation.",
            ),
            Wrap::new([
                Knob::new(speed.clone())
                    .diameter(64.into())
                    .variant(KnobVariant::Orbit)
                    .working_range(spec.normalize(&0.)?, spec.normalize(&100.)?)?
                    .key("working-knob"),
                InlineDecimal::for_parameter(speed)
                    .label("Speed")
                    .key("working-field"),
                Label::new(status).key("working-status"),
            ])
            .key("working-row"),
        ],
    ))
}

fn fader_row(ui: &mut Runtime, shared: Parameter<f32>) -> Result<Element, crate::GalleryError> {
    let mut columns = Vec::new();
    let format = NumberFormat::new(
        "-100 %",
        |value: f32| format!("{value:.0}"),
        |text| {
            text.trim()
                .parse()
                .map_err(|_| NumberInputError::InvalidNumber)
        },
    )
    .unit(|_| "%".into());
    let mut add = |name: &str, parameter: Parameter<f32>| -> Result<(), crate::GalleryError> {
        let spec = parameter.spec()?;
        let zero = spec.normalize(&0.0)?;
        let fader = Fader::new(parameter)
            .fill_origin(FaderOrigin::Position(zero))
            .show_effective(true)
            .markers([zero, spec.normalize(&50.0)?])
            .show_value(true)
            .format(format.clone());
        columns.push(
            Column::new([
                fader.key("fader"),
                Label::new(name.to_owned())
                    .style(TextStyle::Micro)
                    .key("caption"),
            ])
            .align(Align::Center)
            .gap(MetricRole::IconGap)
            .key(name),
        );
        Ok(())
    };
    add("A", shared)?;
    for (id, name, default) in [
        (101, "B", 75.0),
        (102, "C", 25.0),
        (103, "D", -50.0),
        (104, "E", 100.0),
        (105, "F", -25.0),
    ] {
        let (parameter, host) = ui.parameter(
            ParameterId::new(2, id, format!("fader-{name}"))?,
            ParameterSpec::new(format!("Amount {name}"), -100.0, 100.0, default)?,
        )?;
        ui.keep_alive(host);
        add(name, parameter)?;
    }
    Ok(Row::new(columns).key("fader-row"))
}

/// Knobs over whole-number parameters: a voice count beside a field that
/// edits the same value, and a seed too large for an `f32`.
fn stepped_knobs(
    ui: &mut Runtime,
    status: &Signal<String>,
) -> Result<Element, crate::GalleryError> {
    let (voices, voices_host) = ui.parameter(
        ParameterId::new(2, 8, "voice-count")?,
        ParameterSpec::stepped("Voices", 1, 7, 4)?,
    )?;
    let (seed, seed_host) = ui.parameter(
        ParameterId::new(2, 9, "seed")?,
        ParameterSpec::stepped("Seed", 0, 4_294_967_295, 4_294_967_295)?,
    )?;
    let largest = status.clone();
    let host_seed = Element::new(
        "host-seed",
        Button::new("Host writes the largest seed", move |_| {
            let result = seed_host.write_base(4_294_967_295);
            largest.set(format!("Seed: {result:?}"))
        }),
    );
    let fewest = status.clone();
    let host_voices = Element::new(
        "host-voices",
        Button::new("Host sets one voice", move |_| {
            let result = voices_host.write_base(1);
            fewest.set(format!("Voices: {result:?}"))
        }),
    );
    Ok(section(
        "stepped-knobs",
        "Knobs over whole numbers",
        [
            intro(
                "stepped-help",
                "Drag the Voices knob slowly: it moves in whole steps. The arrows and the wheel move one step, and Shift changes nothing. The seed stays exact to the last digit.",
            ),
            Element::new(
                "stepped-row",
                Row::new([
                    Element::new("knob-voices", Knob::new(voices.clone()).show_value(true)),
                    Element::new(
                        "voices-field",
                        InlineInteger::for_parameter(voices).label("Voices"),
                    ),
                    Element::new("knob-seed", Knob::new(seed).show_value(true)),
                ]),
            ),
            Element::new("stepped-actions", Row::new([host_voices, host_seed])),
        ],
    ))
}
