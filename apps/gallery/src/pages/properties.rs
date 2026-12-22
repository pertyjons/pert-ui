//! The Controls › Property grid page: an inspector of labeled editors in
//! accordion sections whose grids share one label column width.
use crate::card::Beside;
use crate::gallery::{intro, page, section};
use pert_ui::prelude::*;
use pert_ui::{Gradient, component::*, parameter::*};
use pert_ui_extras::Knob;

/// The sample object's rendering modes, shown by the mode chooser.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Linear,
    Stepped,
    Smooth,
}

/// The inspector edits one synthetic channel. A fixed-size drawing reads
/// the same values as the controls, including temporary level changes.
#[derive(Clone, PartialEq)]
struct Channel {
    enabled: bool,
    visible: bool,
    mode: Mode,
    voices: i64,
    offset: f32,
    level: f32,
    color: Color,
}

struct ChannelPreview {
    source: ReadSignal<Channel>,
    channel: Channel,
}

impl Component for ChannelPreview {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.channel = cx.read_paint(&self.source)?;
        Ok(())
    }

    fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(space.width().unwrap_or(320.), 166.)?)
    }

    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let c = &self.channel;
        let (w, h) = (p.size().width(), p.size().height());
        if w < 24. || h < 24. {
            return Ok(());
        }
        let base = p.color(ColorRole::SurfaceContainer);
        let ink = if c.enabled {
            c.color
        } else {
            p.color(ColorRole::Muted)
        };
        let wash = Gradient::linear(
            Point::ZERO,
            Point::new(w, h)?,
            [
                (0., base.mix(ink, if c.visible { 0.14 } else { 0. })?),
                (1., base),
            ],
        )?;
        p.fill_shape(
            Rect::from_size(p.size()),
            Shape::rounded(Length::from(8)),
            wash,
        )?;
        if !c.visible {
            let text = p.text("Hidden from overview", Some(w - 24.), TextStyle::Body)?;
            return text.paint(
                p,
                Point::new(
                    (w - text.size().width()) / 2.,
                    (h - text.size().height()) / 2.,
                )?,
                p.color(ColorRole::OnSurface),
            );
        }
        let center = h * (0.5 - 0.12 * c.offset);
        p.fill_rect(
            Rect::new(10., center, w - 20., 1.)?,
            p.color(ColorRole::OnSurface).scale_alpha(0.18)?,
        );
        if !c.enabled {
            return Ok(());
        }
        // Interpolate the same control points for each voice. A small phase
        // difference separates the traces without changing their amplitude.
        for voice in (0..c.voices).rev() {
            let phase = voice as f32 * 0.22;
            let sample = |i: usize| (i as f32 * 1.15 + phase).sin() * c.level * h * 0.31;
            let mut points = Vec::with_capacity(match c.mode {
                Mode::Linear => 13,
                Mode::Stepped => 25,
                Mode::Smooth => 145,
            });
            for i in 0..12 {
                let (a, b) = (sample(i), sample(i + 1));
                let point = |t: f32, value: f32| {
                    Point::new(10. + (w - 20.) * (i as f32 + t) / 12., center - value)
                };
                points.push(point(0., a)?);
                match c.mode {
                    Mode::Linear => {}
                    Mode::Stepped => points.push(point(1., a)?),
                    Mode::Smooth => {
                        for step in 1..12 {
                            let t = step as f32 / 12.;
                            points.push(point(t, a + (b - a) * t * t * (3. - 2. * t))?);
                        }
                    }
                }
                if i == 11 {
                    points.push(point(1., b)?);
                }
            }
            if voice == 0 {
                let mut area = points.clone();
                area.extend([Point::new(w - 10., h - 8.)?, Point::new(10., h - 8.)?]);
                let fill = Gradient::linear(
                    Point::ZERO,
                    Point::new(0., h)?,
                    [(0., ink.scale_alpha(0.42)?), (1., ink.scale_alpha(0.)?)],
                )?;
                p.fill_path(&Path::polygon(area)?, FillRule::NonZero, fill)?;
            }
            let weight = if voice == 0 { 3 } else { 1 };
            let tint = if voice == 0 {
                ink
            } else {
                ink.scale_alpha(0.35)?
            };
            p.stroke_polyline(&points, StrokeStyle::new(Length::from(weight)), tint)?;
        }
        Ok(())
    }
}

/// Builds the page. `level` identifies the knob's sample parameter.
pub(crate) fn property_grid(
    ui: &mut Runtime,
    level: ParameterId,
) -> Result<Element, crate::GalleryError> {
    let form = FormFields::new(ui);
    let name_status = form.field("name")?;
    let name = ui.signal(String::from("Paula 01"));
    let enabled = ui.signal(true);
    let mode = ui.signal(Mode::Linear);
    let voices = ui.signal(4_i64);
    let offset = ui.signal(0.25_f64);
    let color = ui.signal(Color::from_srgb8(0x40, 0x80, 0xd0, 0xff));
    let visible = ui.signal(true);
    let width = ui.signal(Length::new(140.0)?);
    let (knob, host) = ui.parameter(level, ParameterSpec::new("Level", 0.0, 1.0, 0.8)?)?;
    ui.keep_alive(host);
    let outcome = ui.signal("Press Check to apply the gallery's rule for the name.".to_owned());

    let level = knob.snapshot().map(|value| value.effective)?;
    let source = ReadSignal::combine(
        (&enabled, &visible, &mode, &voices, &offset, &level, &color),
        |&(enabled, visible, mode, voices, offset, level, color)| Channel {
            enabled,
            visible,
            mode,
            voices,
            offset: offset as f32,
            level,
            color,
        },
    )?;
    let summary = source.map(|c| {
        if !c.visible {
            return "Turn on Visible to show this channel.".to_owned();
        }
        if !c.enabled {
            return "Audio processing off".to_owned();
        }
        format!(
            "{:?}   ·   {} {}   ·   Level {:.0}%",
            c.mode,
            c.voices,
            if c.voices == 1 { "voice" } else { "voices" },
            c.level * 100.
        )
    })?;
    let preview = Column::new([
        // Reserve both corners in the heading so neither action covers the
        // drawing or competes with the other for pointer and keyboard input.
        Row::new([
            InlineToggle::new(enabled.clone(), "Process audio")
                .icon(Icon::Power)
                .key("preview-power"),
            Label::new(name.map(|n| {
                if n.trim().is_empty() {
                    "Unnamed channel".to_owned()
                } else {
                    n.clone()
                }
            })?)
            .style(TextStyle::Heading)
            .overflow(TextOverflow::Ellipsis)
            .key("preview-name")
            .with_grow(1),
            InlineToggle::new(visible.clone(), "Show channel in overview")
                .icon(Icon::Visibility)
                .key("preview-visible"),
        ])
        .align(Align::Center)
        .key("preview-heading"),
        ChannelPreview {
            channel: source.get()?,
            source,
        }
        .key("channel-preview"),
        Label::new(summary)
            .style(TextStyle::Caption)
            .key("preview-summary"),
    ])
    .key("overview");

    let missing = name.map(|value| value.trim().is_empty())?;
    let changed = name.map(|value| value != "Paula 01")?;
    let general = PropertyGrid::new([
        Property::new(
            "name",
            "Name",
            Element::new("name-input", TextField::new(name.clone())),
        )
        .help("Required. Check shows a left dot for a changed name and a right dot for an empty name.")
        .form(&name_status),
        Property::new(
            "enabled",
            "Enabled",
            Element::new("enabled-input", Checkbox::new(enabled, "Process audio")),
        ),
        Property::new(
            "mode",
            "Interpolation mode",
            Element::new(
                "mode-input",
                Select::new(
                    ui,
                    mode,
                    [
                        Choice::new(Mode::Linear, "Linear"),
                        Choice::new(Mode::Stepped, "Stepped"),
                        Choice::new(Mode::Smooth, "Smooth"),
                    ],
                )?,
            ),
        ),
        Property::new(
            "voices",
            "Voices",
            Element::new(
                "voices-input",
                IntegerInput::new(voices).range(1, 64)?.stepper(true),
            ),
        ),
    ])
    .bind_label_width(width.clone());
    let appearance = PropertyGrid::new([
        Property::new(
            "offset",
            "Offset",
            Element::new(
                "offset-input",
                DecimalInput::new(offset)
                    .range(-1.0, 1.0)?
                    .step(0.05)?
                    .stepper(true),
            ),
        ),
        Property::new(
            "level",
            "Level",
            Element::new("level-input", Knob::new(knob).show_value(true)),
        ),
        Property::new(
            "color",
            "Color",
            Row::new([ColorPicker::new(color)
                .name("Color")
                .into_popover()
                .key("color-input")])
            .key("color-row"),
        ),
        Property::new(
            "visible",
            "Show channel in the overview",
            Element::new("visible-input", Toggle::new(visible, "Visible")),
        ),
    ])
    .bind_label_width(width.clone());

    let (check_name, check_status, check_form) = (name.clone(), name_status.clone(), form.clone());
    let check_outcome = outcome.clone();
    let reset_width = width.clone();
    Ok(page([section(
        "property-grid-section",
        "Property grid",
        [
            intro(
                "property-grid-help",
                "Toggle processing or visibility in the preview corners or in the grids. Press Enter to apply Voices and Offset. Resize both grids by dragging a divider or using Left or Right on a focused grid. Escape cancels.",
            ),
            Beside::new(
                Element::new(
                    "inspector",
                    Accordion::new([
                        Section::new("general", "General", Element::new("general-grid", general)),
                        Section::new(
                            "appearance",
                            "Appearance",
                            Element::new("appearance-grid", appearance),
                        ),
                    ])
                    .expanded(["general", "appearance"]),
                ),
                430.,
                preview,
                290.,
            )
            .detail_first()
            .key("channel-inspector")
            .structural(),
            Element::new(
                "property-actions",
                Wrap::new([
                    Badged::new(Element::new(
                        "property-check",
                        Button::new("Check", move |cx| {
                            check_status.set(if check_name.get()?.trim().is_empty() {
                                FieldStatus::error("A name is required")
                            } else {
                                FieldStatus::Normal
                            })?;
                            let summary = check_form.summary().get()?;
                            check_outcome.set(format!("{} error(s)", summary.errors()))?;
                            check_form.focus_first_error(cx).map(|_| ())
                        }),
                    ))
                    .indicator(CornerPosition::TopLeft, ColorRole::Primary, changed)
                    .indicator(CornerPosition::TopRight, ColorRole::Error, missing)
                    .key("name-status"),
                    Element::new(
                        "property-reset-width",
                        Button::new("Reset label width", move |_| {
                            reset_width.set(Length::new(140.0)?)
                        }),
                    ),
                ]),
            ),
            Element::new("property-outcome", Label::new(outcome.read_only())),
            Element::new(
                "property-width",
                Label::new(width.map(|width| format!("Label width: {} px", width.get()))?),
            ),
        ],
    )]))
}
