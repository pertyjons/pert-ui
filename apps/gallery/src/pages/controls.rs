//! Controls, parameter bindings, toolbar and form examples.
mod wheel;
use crate::card::{Beside, Sheet};
use crate::gallery::{counter, frame, intro, label, page, section, stage};
use crate::samples::{Canvas, KeyPad};
use pert_ui::parameter::*;
use pert_ui::prelude::*;
use pert_ui::windowing::*;
use pert_ui::{IntervalTimer, MotionPreference, component::*};
use pert_ui_extras::{ArcOrigin, Fader, FaderOrigin, Knob, KnobVariant};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

/// Constrain the same mounted toolbar so popovers and edits keep their identity.
struct ToolbarPreview {
    toolbar: Option<Element>,
    narrow: ReadSignal<bool>,
    compact: bool,
}
impl Component for ToolbarPreview {
    fn take_children(&mut self) -> Vec<Element> {
        self.toolbar.take().into_iter().collect()
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.compact = cx.read(&self.narrow)?;
        Ok(())
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        cx.limits(0)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        let width = if self.compact {
            let least = cx.measurement().limits(0)?.minimum().width();
            size.width().min(least.max(360.))
        } else {
            size.width()
        };
        cx.place(0, Rect::new(0., 0., width, size.height())?)
    }
}

fn inline_section(ui: &mut Runtime, id: ParameterId) -> Result<Element, crate::GalleryError> {
    let count = ui.signal(8_i64);
    let time = ui.signal(0.0009_f64);
    let (glide, host) = ui.parameter(id, ParameterSpec::new("Glide", 0.0, 2.0, 0.9)?)?;
    let feedback = ui.signal(String::from("Reset restores all three controls."));
    let reset_feedback = feedback.clone();
    let count_reset = count.clone();
    let time_reset = time.clone();
    let milliseconds = NumberFormat::new(
        "9999.00 ms",
        |value: f64| format!("{:.2}", value * 1000.0),
        |text| {
            text.trim()
                .replace(',', ".")
                .parse::<f64>()
                .map(|value| value / 1000.0)
                .map_err(|_| NumberInputError::InvalidNumber)
        },
    )
    .edit_text(|value| (value * 1000.0).to_string());
    let inline = section(
        "inline-numbers",
        "Inline controls",
        [
            intro(
                "inline-help",
                "Drag a value to adjust it; click it or press Enter/F2 to type. Arrows/wheel adjust the focused control, Shift adjusts finely, Escape cancels.",
            ),
            Element::new(
                "inline-top-row",
                Wrap::new([
                    Element::new(
                        "inline-glide",
                        InlineSlider::new(glide.clone()).label("Glide").unit("s"),
                    ),
                    Element::new(
                        "inline-volume",
                        InlineInteger::new(count.clone())
                            .range(0, 100)?
                            .label("Vol")
                            .unit("%"),
                    ),
                    Element::new(
                        "inline-time",
                        InlineDecimal::new(time.clone())
                            .range(0.0, 2.0)?
                            .step(0.0001)?
                            .label("Delay")
                            .unit("ms")
                            .format(milliseconds),
                    ),
                    Element::new(
                        "inline-reset",
                        Button::new("Reset", move |_| {
                            count_reset.set(8)?;
                            time_reset.set(0.0009)?;
                            let result = host.write_base(0.9);
                            reset_feedback.set(format!("Parameter reset: {result:?}"))?;
                            Ok(())
                        }),
                    ),
                ]),
            ),
            Element::new("inline-feedback", Label::new(feedback.map(Clone::clone)?)),
            Element::new(
                "inline-count-saved",
                Label::new(count.map(|value| format!("Saved integer: {value}"))?),
            ),
            Element::new(
                "inline-time-saved",
                Label::new(time.map(|value| format!("Saved time: {value} s"))?),
            ),
            Element::new(
                "inline-glide-saved",
                Label::new(glide.snapshot().map(|value| match value.preview {
                    Some(preview) => format!("Glide: saved {}, previewing {preview}", value.base),
                    None => format!("Glide: saved {}", value.base),
                })?),
            ),
            Element::new(
                "inline-readonly",
                InlineInteger::new(count)
                    .range(0, 100)?
                    .label("Read-only")
                    .unit("%")
                    .read_only(),
            ),
        ],
    );
    Ok(inline)
}
pub(crate) fn toolbar_page(
    ui: &mut Runtime,
    glide: ParameterId,
    strip_ids: [ParameterId; 3],
) -> Result<Element, crate::GalleryError> {
    let playing = ui.signal(false);
    let armed = ui.signal(false);
    let looping = ui.signal(true);
    let metronome = ui.signal(false);
    let tempo = ui.signal(120_i64);
    let snap = ui.signal("1/16");
    let tool = ui.signal("select");
    let erasing = ui.signal(false);
    let name = ui.signal(String::from("SID lead"));
    let position = ui.signal(String::from("001:01:000"));
    let load = ui.signal(0.18_f64);
    let status = ui.signal(String::from(
        "Toolbar actions are synthetic; nothing plays.",
    ));
    let percent = || {
        NumberFormat::new(
            "100",
            |v: f64| format!("{:.0}", v * 100.0),
            |_| Err(NumberInputError::InvalidNumber),
        )
        .unit(|_| "%".into())
    };
    // Stop is a registered command: its icon button grays out with the
    // command and its tooltip shows the shortcut.
    let stop = {
        let stop_status = status.clone();
        let stop_state = playing.clone();
        let stop_position = position.clone();
        ui.register_command(
            "Stop",
            CommandScope::Application,
            vec![KeyChord::named(KeyCode::F7)],
            move |_, _| {
                stop_state.set(false)?;
                stop_position.set("001:01:000".into())?;
                stop_status.set("Stop pressed (synthetic).".into())?;
                Ok(())
            },
        )?
    };
    ui.command_enabled_signal(&stop, playing.read_only())?;
    let transport = {
        let play_status = status.clone();
        let play_state = playing.clone();
        ToolGroup::new(
            "transport",
            [
                Element::new(
                    "play",
                    Button::icon(Icon::PlayArrow, "Play", move |_| {
                        play_state.set(true)?;
                        play_status.set("Play pressed (synthetic).".into())?;
                        Ok(())
                    })
                    .frameless(),
                ),
                Element::new(
                    "stop",
                    Tooltip::command(
                        ui,
                        Element::new(
                            "button",
                            Button::command_icon(ui, &stop, Icon::Stop, |_, _| Ok(()))?.frameless(),
                        ),
                        &stop,
                    )?,
                ),
                Element::new(
                    "record",
                    InlineToggle::new(armed.clone(), "Record arm").icon(Icon::Record),
                ),
                Element::new(
                    "loop",
                    InlineToggle::new(looping.clone(), "Loop").icon(Icon::Repeat),
                ),
                Element::new(
                    "metronome",
                    InlineToggle::new(metronome.clone(), "Metronome").icon(Icon::Timer),
                ),
            ],
        )
        .essential()
    };
    let tempo_group = ToolGroup::new(
        "tempo",
        [
            Element::new(
                "bpm",
                InlineInteger::new(tempo.clone())
                    .range(20, 300)?
                    .label("Tempo")
                    .unit("bpm")
                    .stepper(true),
            ),
            Element::new(
                "snap",
                InlineSelect::new(
                    ui,
                    snap.clone(),
                    [
                        Choice::new("bar", "Bar").with_description("Align to the start of a bar."),
                        Choice::new("1/4", "1/4").with_description("Align to quarter notes."),
                        Choice::new("1/8", "1/8").with_description("Align to eighth notes."),
                        Choice::new("1/16", "1/16").with_description("Align to sixteenth notes."),
                        Choice::new("off", "Off")
                            .with_description("Move freely between grid lines."),
                    ],
                )?
                .label("Snap"),
            ),
        ],
    );
    let tools = {
        let erasing = erasing.clone();
        ToolGroup::new(
            "tools",
            [Element::new(
                "mode",
                InlineChoice::new(
                    tool.clone(),
                    [
                        Choice::icon("select", Icon::Edit, "Select"),
                        Choice::icon("erase", Icon::Delete, "Erase"),
                        Choice::icon("cut", Icon::Remove, "Split"),
                    ],
                )?
                .on_change(move |_, value| erasing.set(*value == "erase")),
            )
            .with_label("Tool")],
        )
    };
    let erase_options = {
        let whole = ui.signal(false);
        ToolGroup::new(
            "erase-options",
            [Element::new(
                "whole-notes",
                InlineToggle::new(whole, "Erase whole notes").glyph("W"),
            )],
        )
        .visible_signal(erasing.read_only())
    };
    let session = ToolGroup::new(
        "session",
        [
            Element::new(
                "name",
                InlineText::new(name.clone()).placeholder("Untitled"),
            )
            .with_label("Session name"),
            Element::new(
                "position",
                InlineReadout::new(position.read_only())
                    .label("Pos")
                    .width_hint("000:00:000"),
            ),
            Element::new(
                "load",
                InlineReadout::formatted(load.read_only(), percent()).label("CPU"),
            ),
        ],
    )
    .collapse_first();
    let toolbar = Toolbar::new(
        ui,
        [
            transport,
            ToolGroup::separator("transport-divider"),
            tempo_group,
            tools,
            erase_options,
            ToolGroup::spacer("spacer"),
            session,
        ],
    )?;
    let status_bar = Toolbar::new(
        ui,
        [
            ToolGroup::new(
                "status-text",
                [Element::new("message", Label::new(status.read_only()))],
            )
            .essential(),
            ToolGroup::spacer("status-spacer"),
            ToolGroup::new(
                "status-readouts",
                [
                    Element::new(
                        "position",
                        InlineReadout::new(position.read_only())
                            .label("Pos")
                            .width_hint("000:00:000"),
                    ),
                    Element::new(
                        "load",
                        InlineReadout::formatted(load.read_only(), percent()).label("CPU"),
                    ),
                ],
            ),
        ],
    )?
    .attached_below();
    let narrow = ui.signal(false);
    let strip = channel_strip(ui, strip_ids)?;
    let bump_load = load.clone();
    let bump_position = position.clone();
    Ok(page([
        frame(
            "toolbar-example",
            "A toolbar",
            [
                intro(
                    "toolbar-help",
                    "More holds groups that no longer fit. Double-click the session name or press F2 to edit it. Select the eraser to reveal its extra options.",
                ),
                Checkbox::new(narrow.clone(), "Narrow preview").key("narrow-toolbar"),
                ToolbarPreview {
                    toolbar: Some(toolbar.key("global-toolbar")),
                    narrow: narrow.read_only(),
                    compact: false,
                }
                .key("toolbar-preview")
                .structural(),
                Element::new(
                    "toolbar-mirror",
                    Wrap::new([
                        Element::new(
                            "playing-mirror",
                            Label::new(playing.map(|v| format!("Playing: {v}"))?),
                        ),
                        Element::new(
                            "armed-mirror",
                            Label::new(armed.map(|v| format!("Armed: {v}"))?),
                        ),
                        Element::new(
                            "tempo-mirror",
                            Label::new(tempo.map(|v| format!("Tempo: {v} bpm"))?),
                        ),
                        Element::new(
                            "snap-mirror",
                            Label::new(snap.map(|v| format!("Snap: {v}"))?),
                        ),
                        Element::new(
                            "tool-mirror",
                            Label::new(tool.map(|v| format!("Tool: {v}"))?),
                        ),
                        Element::new(
                            "name-mirror",
                            Label::new(name.map(|v| format!("Name: {v}"))?),
                        ),
                        Element::new(
                            "advance",
                            Button::new("Advance readouts", move |_| {
                                bump_position.set("017:03:120".into())?;
                                bump_load.set(0.63)?;
                                Ok(())
                            }),
                        ),
                    ]),
                ),
            ],
        ),
        inline_section(ui, glide)?,
        strip,
        section(
            "status-bar-section",
            "Status bar",
            [
                intro(
                    "status-help",
                    "A toolbar attached below its content draws its border on the top edge.",
                ),
                Element::new("status-bar", status_bar),
            ],
        ),
    ]))
}

fn channel_strip(ui: &mut Runtime, ids: [ParameterId; 3]) -> Result<Element, crate::GalleryError> {
    let [pan_id, send_id, level_id] = ids;
    let (pan, pan_host) = ui.parameter(pan_id, ParameterSpec::new("Pan", -1.0, 1.0, 0.0)?)?;
    let (send, send_host) = ui.parameter(send_id, ParameterSpec::new("Send", 0.0, 1.0, 0.25)?)?;
    let (level, level_host) =
        ui.parameter(level_id, ParameterSpec::new("Level", 0.0, 1.0, 0.8)?)?;
    ui.keep_alive((pan_host, send_host, level_host));
    let muted = ui.signal(false);
    let solo = ui.signal(false);
    // Decibel presentation is supplied by the application, not the library.
    let decibels = NumberFormat::new(
        "-inf dB",
        |gain: f32| {
            if gain <= 0.0 {
                "-inf".into()
            } else {
                format!("{:.1}", 20.0 * gain.log10())
            }
        },
        |text| {
            let text = text.trim();
            if text.eq_ignore_ascii_case("-inf") {
                return Ok(0.0);
            }
            text.replace(',', ".")
                .parse::<f32>()
                .map(|db| 10f32.powf(db / 20.0))
                .map_err(|_| NumberInputError::InvalidNumber)
        },
    );
    Ok(section(
        "channel-strip",
        "Channel strip",
        [
            intro(
                "strip-help",
                "Inline sliders for pan and send, inline toggles for mute and solo, and an inline level slider with a decibel format supplied by the gallery.",
            ),
            Element::new(
                "strip-row",
                Wrap::new([
                    Element::new("pan", InlineSlider::new(pan).label("Pan")),
                    Element::new("send", InlineSlider::new(send).label("Send")),
                    Element::new("mute", InlineToggle::new(muted.clone(), "Mute").glyph("M")),
                    Element::new("solo", InlineToggle::new(solo.clone(), "Solo").glyph("S")),
                    Element::new(
                        "level",
                        InlineSlider::new(level).label("Level").format(decibels),
                    ),
                ]),
            ),
            Element::new(
                "strip-mirror",
                Label::new(muted.map(|v| format!("Muted: {v}"))?),
            ),
        ],
    ))
}

/// The size, in logical pixels, of a text style's metric, read when measured
/// and painted so that it follows the theme.
struct StyleSize(TextStyle);
impl StyleSize {
    fn text(size: f32) -> String {
        if size.fract() == 0.0 {
            format!("{size} px")
        } else {
            format!("{size:.1} px")
        }
    }
}
impl pert_ui::component::Component for StyleSize {
    fn update(&mut self, _: &mut pert_ui::component::UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(
        &self,
        cx: &pert_ui::component::MeasureContext<'_>,
        _: Constraints,
    ) -> Result<Size, RuntimeError> {
        let text = Self::text(cx.metric(self.0.metric()));
        Ok(cx.text(&text, None, TextStyle::MonospaceCaption)?.size())
    }
    fn paint(
        &self,
        p: &mut pert_ui::component::Painter,
    ) -> Result<(), pert_ui::component::DrawError> {
        let text = Self::text(p.metric(self.0.metric()));
        let layout = p.text(&text, None, TextStyle::MonospaceCaption)?;
        let muted = p.color(ColorRole::Muted);
        layout.paint(p, Point::new(0.0, 0.0)?, muted)
    }
}

/// Every text style, largest first, with its name, its size and a sample.
fn specimen_ladder() -> Result<Element, RuntimeError> {
    let styles = [
        ("Heading", TextStyle::Heading, "Heading — Body family"),
        (
            "Body",
            TextStyle::Body,
            "Body — Åäö, café, Ελληνικά, Кириллица",
        ),
        ("Monospace", TextStyle::Monospace, "Monospace — 0123456789"),
        ("Caption", TextStyle::Caption, "Caption — supporting text"),
        (
            "MonospaceCaption",
            TextStyle::MonospaceCaption,
            "MonospaceCaption — 0123456789",
        ),
        (
            "Micro",
            TextStyle::Micro,
            "Micro — a small badge or tick label",
        ),
        (
            "MonospaceMicro",
            TextStyle::MonospaceMicro,
            "MonospaceMicro — 0123456789",
        ),
    ];
    let cells = styles.into_iter().flat_map(|(name, style, sample)| {
        [
            Label::new(name)
                .style(TextStyle::MonospaceCaption)
                .color_role(ColorRole::Muted)
                .key(format!("{name}-name")),
            StyleSize(style).key(format!("{name}-size")),
            Label::new(sample)
                .style(style)
                .key(format!("{name}-sample")),
        ]
    });
    Ok(Grid::new(
        [Track::CONTENT, Track::CONTENT, Track::weighted(1.0)?],
        cells,
    )?
    .column_gap(MetricRole::SectionGap)
    .row_gap(MetricRole::ItemGap)
    .key("ladder"))
}

pub(crate) fn typography(ui: &Runtime) -> Result<Element, crate::GalleryError> {
    Ok(page([
        crate::pages::bench::text_label(ui)?,
        section(
            "typography",
            "Typography",
            [
                intro(
                    "ladder-help",
                    "Each text style is a theme role with its own size metric, shown here in logical pixels; Shape & measurements changes them.",
                ),
                specimen_ladder()?,
                label(
                    "wrapping",
                    "Long labels wrap automatically. Resize this window to see text reflow while controls preserve their state.",
                ),
                Element::new(
                    "table",
                    Grid::new(
                        [
                            Track::CONTENT,
                            // Narrow enough to stay inside the section at the
                            // narrowest width the page sweep lays out.
                            Track::fixed(72.into()),
                            Track::fixed(88.into()),
                        ],
                        [
                            "Item", "Count", "Value", "Input A", "12", "0.25", "Input B", "8",
                            "-1.50", "Total", "20", "42.00",
                        ]
                        .into_iter()
                        .enumerate()
                        .map(|(i, text)| {
                            Element::new(
                                format!("cell-{i}"),
                                Label::new(text).style(TextStyle::Monospace),
                            )
                        }),
                    )?,
                ),
            ],
        ),
        section(
            "drawing",
            "Custom drawing through Painter",
            [
                intro(
                    "help",
                    "A custom component paints through Painter. Each panel uses one operation: solid rectangles, a clip that cuts a sun to its window, and a coverage mask tinted with a theme color. The colors are theme roles, so the drawing follows the theme.",
                ),
                Element::new("canvas", Canvas::new()?),
            ],
        ),
    ]))
}
pub(crate) fn buttons(
    ui: &Runtime,
    status: &Signal<String>,
) -> Result<Element, crate::GalleryError> {
    let message = ui.signal("This label follows a signal.".to_owned());
    // Each completed press counts beside the button; a cancelled one does not.
    let presses = ui.signal(0_u32);
    let standard = {
        let (presses, status) = (presses.clone(), status.clone());
        Button::new("Standard action", move |_| {
            presses.set(presses.get()?.saturating_add(1))?;
            status.set("Standard action activated".to_owned())
        })
        .key("standard")
    };
    let pressed = presses.map(|count| match count {
        0 => "Not pressed yet".to_owned(),
        1 => "Pressed once".to_owned(),
        count => format!("Pressed {count} times"),
    })?;
    Ok(page([
        crate::pages::bench::button(ui)?,
        section(
            "buttons",
            "Buttons and bound labels",
            [
                intro(
                    "help",
                    "Press Standard action, then drag outside or press Escape to cancel. Only a completed press changes its count.",
                ),
                Element::new(
                    "actions",
                    Wrap::new([
                        standard,
                        Label::new(pressed)
                            .color_role(ColorRole::Muted)
                            .key("standard-count"),
                        Element::new(
                            "change",
                            Button::new("Change bound text", {
                                let message = message.clone();
                                move |_| {
                                    message
                                        .set("The signal changed; this label refreshed.".to_owned())
                                }
                            }),
                        ),
                    ]),
                ),
                Element::new("bound", Label::new(message.read_only())),
                counter(ui, "counter")?,
            ],
        ),
        crate::pages::text::button_adornments(status),
    ]))
}
/// The application side of the parameter-families page: host owners, their
/// delivery monitors and an undo stack fed only by terminal notifications.
struct FamilyHost {
    hosts: HashMap<ParameterId, AnyParameterHost>,
    _monitors: Vec<AnyDeliveryMonitor>,
    undo: Rc<RefCell<Vec<(ParameterId, AnyValue)>>>,
}

/// Four parameter families created from host descriptors, each bound to its
/// standard and inline controls. A synthetic UI-thread host records an undo
/// entry for every committed edit from its terminal sink; "Undo" writes the
/// recorded value back as an authoritative host write.
pub(crate) fn parameter_families(
    ui: &mut Runtime,
    status: &Signal<String>,
) -> Result<Element, crate::GalleryError> {
    Ok(family_page(ui, status)?)
}
fn family_page(ui: &mut Runtime, status: &Signal<String>) -> Result<Element, RuntimeError> {
    let choice = |id: &str, label: &str, help: &str| -> Result<ChoiceOption, ParameterError> {
        Ok(ChoiceOption::new(ChoiceId::new(id)?, label).with_description(help))
    };
    let descriptors = [
        (
            ParameterId::new(3, 1, "cutoff")?,
            AnySpec::from(
                ParameterSpec::new("Cutoff", 20.0, 20_000.0, 1_000.0)?
                    .with_mapping(ParameterMapping::Logarithmic)?,
            ),
        ),
        (
            // A power mapping gives the low end of a range that includes zero
            // more travel, which a logarithmic mapping cannot.
            ParameterId::new(3, 6, "drive")?,
            AnySpec::from(
                ParameterSpec::new("Drive", 0.0, 10.0, 1.0)?
                    .with_mapping(ParameterMapping::Power(PowerExponent::new(2.0)?))?,
            ),
        ),
        (
            ParameterId::new(3, 2, "voices")?,
            AnySpec::from(ParameterSpec::stepped("Voices", 1, 16, 8)?),
        ),
        (
            ParameterId::new(3, 3, "bypass")?,
            AnySpec::from(ParameterSpec::boolean("Bypass", false)?),
        ),
        (
            ParameterId::new(3, 4, "waveform")?,
            AnySpec::from(ParameterSpec::choices(
                "Waveform",
                [
                    choice("sine", "Sine", "A smooth cycle with a single frequency.")?,
                    choice("saw", "Saw", "A rising ramp with an abrupt return.")?,
                    choice(
                        "square",
                        "Square",
                        "A cycle alternating between two levels.",
                    )?,
                ],
                ChoiceId::new("sine")?,
            )?),
        ),
    ];
    let undo = Rc::new(RefCell::new(Vec::new()));
    let mut hosts = HashMap::new();
    let mut monitors = Vec::new();
    let mut rows = Vec::new();
    for (id, spec) in descriptors {
        let (parameter, host) = ui.parameter_any(id.clone(), spec)?;
        let stack = undo.clone();
        let parameter_id = id.clone();
        monitors.push(host.on_outcome(move |event| {
            // Record application undo for commits only, keyed by the parameter.
            if let EditOutcome::Committed { .. } = event.outcome() {
                stack
                    .borrow_mut()
                    .push((parameter_id.clone(), event.begin_value()));
            }
            Ok(())
        })?);
        rows.push(match parameter {
            AnyParameter::Continuous(parameter)
                if matches!(parameter.spec()?.mapping(), ParameterMapping::Power(_)) =>
            {
                power_card(&parameter)?
            }
            AnyParameter::Continuous(parameter) => logarithmic_card(&parameter)?,
            AnyParameter::Stepped(parameter) => stepped_card(&parameter),
            AnyParameter::Boolean(parameter) => boolean_card(&parameter),
            AnyParameter::Choice(parameter) => choice_card(ui, &parameter),
        });
        hosts.insert(id, host);
    }
    let family = FamilyHost {
        hosts,
        _monitors: monitors,
        undo,
    };
    // Undo sits above the cards, where the page's Try it points, and says
    // what it restored next to it.
    let log = ui.signal("Edit a value, then undo it here.".to_owned());
    let (shown, status) = (log.clone(), status.clone());
    let undo = Element::new(
        "undo",
        Button::new("Undo last edit", move |_| {
            let last = family.undo.borrow_mut().pop();
            let message = match last {
                None => "Nothing to undo.".to_owned(),
                Some((id, value)) => match family.hosts.get(&id) {
                    Some(host) => match host.write_base(value.clone()) {
                        Ok(()) => format!("Undo restored {} to {}.", id.key(), plain(&value)),
                        Err(error) => format!("Undo rejected: {error}"),
                    },
                    None => format!("Undo entry names no parameter: {}.", id.key()),
                },
            };
            status.set(message.clone())?;
            shown.set(message)
        })
        .leading_icon(Icon::Undo),
    );
    rows.insert(
        0,
        Wrap::new([undo, label("undo-log", log.read_only())]).key("undo-row"),
    );
    Ok(page(rows))
}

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
        let mut controls = Vec::new();
        for (key, title, delta) in [
            ("decrease", "Decrease", -5.0),
            ("increase", "Increase", 5.0),
        ] {
            let parameter = parameter.clone();
            let status = status.clone();
            controls.push(Element::new(
                key,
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
                }),
            ));
        }
        controls.push(Element::new(
            "readout",
            Label::new(parameter.snapshot().map(|value| match value.preview {
                Some(preview) => format!(
                    "Saved {:.2}, previewing {preview:.2}, in effect {:.2}",
                    value.base, value.effective
                ),
                None => format!("Saved {:.2}, in effect {:.2}", value.base, value.effective),
            })?)
            .style(TextStyle::Monospace),
        ));
        editors.push(section(
            &format!("editor-{editor}"),
            &format!("Shared parameter editor {}", editor + 1),
            [Element::new("controls", Wrap::new(controls))],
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
                intro("try-knobs", "Drag a knob or slider. Base is the saved value. Preview follows the drag until you release or press Escape. Turn on the overlay to hold Effective at 25% while you edit."),
                Beside::new(knobs, 380., Sheet::new([
                    Slider::new(parameter.clone()).show_value(true).unit("%").key("slider"),
                    amount_diagram(&parameter)?,
                    Wrap::new([overlay_button, overlay_label]).key("overlay"),
                ]).gap(MetricRole::ItemGap).key("readings"), 350.).key("amount-view"),
                Element::new("knob-help", Collapsible::new("How these controls differ",
                    label("details", "Orbit fills its arc from the default and marks zero and 50%. Diode shows a signed percentage. Focus a control and use the arrows to step, hold Shift for finer movement, press Escape during a drag to cancel, or press Backspace to reset."))),
            ],
        ),
        section("faders", "Vertical faders", [
            label("try-faders", "Drag A to move the knobs above. The other faders are independent. Double-click to reset each to its own default. The marks indicate zero and 50%."),
            faders,
        ]),
        working_range(ui)?,
        typed_range(ui)?,
        price_filter(ui)?,
        wheel::trial(ui)?,
        stepped,
        section(
            "parameters",
            "One parameter, multiple editing views",
            std::iter::once(intro("help", "Increase one editor and watch the other follow. Compare cancelling a preview, denying edits and resetting the value from the host.")).chain(editors),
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
        let v = s.preview.unwrap_or(s.base);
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
        columns.push(Element::new(
            name,
            Column::new([
                Element::new("fader", fader),
                Element::new(
                    "caption",
                    Label::new(name.to_owned()).style(TextStyle::Micro),
                ),
            ])
            .align(Align::Center)
            .gap(MetricRole::IconGap),
        ));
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
    Ok(Element::new("fader-row", Row::new(columns)))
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

const KEY_PAD_HELP: &str = "The keys show physical positions on a US keyboard. Hold A and S, wait for repeats, then release one. Other keys appear in the readout.";
pub(crate) fn keyboard() -> Element {
    page([section(
        "keyboard",
        "Multi-key input",
        [
            intro("help", KEY_PAD_HELP),
            Element::new("key-pad", KeyPad::default()).with_label("Physical keyboard"),
        ],
    )])
}

pub(crate) fn controls(ui: &Runtime) -> Result<Element, RuntimeError> {
    let enabled = ui.signal(true);
    let mode = ui.signal("first");
    let options = [
        Choice::new("first", "Amiga 500"),
        Choice::new("unavailable", "Amiga 600").disabled(),
        Choice::new("second", "Amiga 1200"),
    ];
    Ok(page([
        crate::pages::bench::on_off(ui)?,
        crate::pages::bench::choice(ui)?,
        section(
            "shared-controls",
            "One value, different controls",
            [
                intro(
                    "shared-help",
                    "Change either switch or choose a computer. The other control follows the same binding, even when disabled.",
                ),
                Wrap::new([
                    Checkbox::new(enabled.clone(), "Enabled").key("checkbox"),
                    Toggle::new(enabled.clone(), "Enabled").key("toggle"),
                    Checkbox::new(enabled, "Disabled mirror")
                        .disabled()
                        .key("disabled"),
                ])
                .key("boolean"),
                Wrap::new([
                    RadioGroup::new(mode.clone(), options.clone())?
                        .key("radio")
                        .with_label("Computer"),
                    Select::new(ui, mode, options)?
                        .key("dropdown")
                        .with_label("Computer"),
                ])
                .key("shared-mode"),
            ],
        ),
        proposal_example(ui)?,
        changing_choices(ui)?,
        grouped_choices(ui)?,
    ]))
}

fn grouped_choices(ui: &Runtime) -> Result<Element, RuntimeError> {
    let source = ui.signal("none");
    let modules = [
        ("LFO 1", ["lfo1-out", "lfo1-inverted"]),
        ("LFO 2", ["lfo2-out", "lfo2-inverted"]),
        ("Envelope 1", ["env1-out", "env1-inverted"]),
    ];
    let options = [Choice::new("none", "None")]
        .into_iter()
        .chain(ChoiceGroup::new(
            "Macros",
            [
                Choice::new("macro1", "Macro 1"),
                Choice::new("macro2", "Macro 2"),
            ],
        ))
        .chain(modules.into_iter().flat_map(|(module, [out, inverted])| {
            ChoiceGroup::new(
                module,
                [Choice::new(out, "Out"), Choice::new(inverted, "Inverted")],
            )
        }));
    Ok(section(
        "grouped-choices",
        "Grouped options in one dropdown",
        [
            intro(
                "grouped-help",
                "Open the list: each module's outputs sit under its heading, and the closed dropdown names the module beside the output.",
            ),
            Element::new(
                "modulation-source",
                Select::new(ui, source.clone(), options)?,
            )
            .with_label("Source"),
            label(
                "saved-modulation-source",
                source.map(|value| format!("Saved source: {value}"))?,
            ),
        ],
    ))
}

fn proposal_example(ui: &Runtime) -> Result<Element, RuntimeError> {
    let accepted = ui.signal(false);
    let proposal = ui.signal(None::<bool>);
    let writer = proposal.clone();
    let control = Dynamic::new(&accepted, move |_, &value| {
        let writer = writer.clone();
        Checkbox::controlled(value, "Enable preview", move |_, proposed| {
            writer.set(Some(proposed))
        })
        .key("controlled-checkbox")
    })
    .key("accepted-model");
    let pending = proposal.map(Option::is_some)?;
    let summary = proposal.map(|p| {
        match p {
            Some(true) => "Proposed: on",
            Some(false) => "Proposed: off",
            None => "No pending change",
        }
        .to_owned()
    })?;
    Ok(section(
        "proposals",
        "Application-controlled checkbox",
        [
            intro(
                "proposal-help",
                "Check Enable preview. The proposal appears below; the check mark changes when you accept it.",
            ),
            control,
            label("proposal-value", summary),
            Element::new(
                "accept-proposal",
                Button::new("Accept proposal", move |_| {
                    if let Some(value) = proposal.get()? {
                        accepted.set(value)?;
                        proposal.set(None)?;
                    }
                    Ok(())
                })
                .enabled(pending),
            ),
        ],
    ))
}

fn changing_choices(ui: &Runtime) -> Result<Element, RuntimeError> {
    let value = ui.signal("local");
    let remote = ui.signal(false);
    let descending = ui.signal(false);
    let options = ReadSignal::combine((&remote, &descending), |(available, descending)| {
        let sources = DataSource::new([
            ("local", "Local"),
            ("studio", "Studio"),
            ("remote", "Remote"),
        ])
        .filtered(|row| *available || row.0 != "remote");
        let direction = if *descending {
            SortDirection::Descending
        } else {
            SortDirection::Ascending
        };
        sources
            .sorted_by(direction, |a, b| a.1.cmp(b.1))
            .choices(|row| row.0, |row| row.1)
    })?;
    Ok(section(
        "changing-choices",
        "A changing option list",
        [
            intro(
                "source-help",
                "Press Update sources, then open the list. The Remote option appears or disappears after two seconds. The saved choice changes only when you choose an option.",
            ),
            Element::new(
                "reload-sources",
                Button::new("Update sources", move |cx| {
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        let remote = remote.clone();
                        cx.spawn(
                            || std::thread::sleep(std::time::Duration::from_secs(2)),
                            move |()| remote.set(!remote.get()?),
                        )
                        .map(|_| ())
                    }
                    #[cfg(target_arch = "wasm32")]
                    {
                        let remote = remote.clone();
                        cx.defer(move |ui| {
                            let slot: Rc<RefCell<Option<pert_ui::IntervalTimer>>> =
                                Rc::new(RefCell::new(None));
                            let cancel_slot = slot.clone();
                            let timer =
                                ui.start_interval(std::time::Duration::from_secs(2), move |_| {
                                    if let Some(timer) = cancel_slot.borrow_mut().take() {
                                        timer.cancel();
                                    }
                                    remote.set(!remote.get()?)
                                })?;
                            *slot.borrow_mut() = Some(timer);
                            Ok(())
                        })
                        .map(|_| ())
                    }
                }),
            ),
            Checkbox::new(descending, "Sort sources Z to A").key("sort-sources"),
            Element::new("source-choice", Select::bound(ui, value.clone(), options))
                .with_label("Source"),
            label(
                "saved-source",
                value.map(|value| format!("Saved source: {value}"))?,
            ),
        ],
    ))
}

pub(crate) fn popups(ui: &Runtime) -> Result<Element, RuntimeError> {
    let status = ui.signal("Choose an action from the menu.".to_owned());
    let menu_status = status.clone();
    let open = ui.signal(false);
    let show = open.clone();
    let close = open.clone();
    let row = |key: &str, name: &str, action: Element| {
        Wrap::new([
            Container::new(Label::new(name).style(TextStyle::Caption).key("label"))
                .preferred_size(Size::from([110, 22]))
                .key("caption"),
            action,
        ])
        .key(key)
    };
    Ok(page([
        tooltip_sides()?,
        section(
            "surfaces",
            "Menus, popovers and delayed help",
            [
                row(
                    "menu-row",
                    "Menu",
                    Element::new(
                        "action-menu",
                        Menu::new(
                            ui,
                            "Actions",
                            vec![
                                MenuItem::new("apply", "Apply", move |_| {
                                    menu_status.set("Apply selected.".into())
                                }),
                                MenuItem::new("unavailable", "Unavailable", |_| Ok(())).disabled(),
                            ],
                        )?,
                    ),
                ),
                Element::new("menu-status", Label::new(status.read_only())),
                row(
                    "help-row",
                    "Tooltip",
                    Element::new(
                        "help-tooltip",
                        Tooltip::new(
                            Element::new(
                                "help-trigger",
                                Button::new("Hover or focus for help", |_| Ok(())),
                            ),
                            "Help appears after 500 ms, uses no polling and never takes focus.",
                        ),
                    ),
                ),
                row(
                    "popover-row",
                    "Popover",
                    Element::new(
                        "popover-demo",
                        Popover::new(
                            open,
                            Element::new(
                                "popover-trigger",
                                Button::new("Open popover", move |_| show.set(true)),
                            ),
                            Element::new(
                                "popover-content",
                                Column::new([
                                    Element::new(
                                        "explanation",
                                        Label::new(
                                            "This surface escapes the page clip. Escape or an outside click closes it.",
                                        ),
                                    ),
                                    Element::new(
                                        "close-popover",
                                        Button::new("Close", move |_| close.set(false)),
                                    ),
                                ]),
                            ),
                        ),
                    ),
                ),
            ],
        ),
    ]))
}

/// Each tile starts its own delay. The whole grid remains the placement
/// anchor so help always clears the other tiles.
struct HelpCompass {
    help: PartTooltip<usize>,
    anchor: Option<Rect>,
}

impl Component for HelpCompass {
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        if matches!(event.kind(), PointerKind::Move | PointerKind::Press(_)) {
            // Layout refreshes deliver a move even for a stationary pointer.
            let anchor = cx.size().map(Rect::from_size);
            if self.anchor != anchor {
                self.anchor = anchor;
                self.help.point(cx, None);
            }
            let tile = cx
                .to_local(event.position())
                .zip(self.anchor)
                .filter(|(point, rect)| rect.contains(*point) && cx.pointer_inside())
                .map(|(point, rect)| {
                    let third = |at: f32, extent: f32| {
                        if at < extent / 3. {
                            0
                        } else if at > extent * 2. / 3. {
                            2
                        } else {
                            1
                        }
                    };
                    third(point.y(), rect.height()) * 3 + third(point.x(), rect.width())
                });
            // A visible tooltip keeps its side. End the previous hover before
            // starting another so placement uses the new pointer position.
            if self.help.hovered().copied() != tile {
                self.help.point(cx, None);
                self.help.point(cx, tile);
            }
            if matches!(event.kind(), PointerKind::Press(_)) {
                self.help.dismiss(cx);
            }
        } else if matches!(event.kind(), PointerKind::Leave | PointerKind::Scroll(_)) {
            self.help.point(cx, None);
        }
        Ok(InputOutcome::Ignored)
    }

    fn cancel_input(&mut self, cx: &mut EventContext) {
        self.help.point(cx, None);
    }

    fn hover_changed(&mut self, cx: &mut EventContext, inside: bool) {
        if !inside {
            self.help.point(cx, None);
        }
    }

    fn dismiss_surface(
        &mut self,
        cx: &mut EventContext,
        _: SurfaceDismissal,
    ) -> Result<(), RuntimeError> {
        self.help.dismiss(cx);
        Ok(())
    }

    fn child_surface(&self, key: &str) -> Option<SurfaceKind> {
        (key == "help").then_some(SurfaceKind::Tooltip)
    }

    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let part = self.help.hovered().copied().zip(self.anchor);
        if self
            .help
            .update(cx, part, false, |_| "Help on the side you chose".into())?
        {
            cx.request_children(self.help.panel().into_iter().collect());
        }
        Ok(())
    }

    fn arrange(&self, cx: &mut ArrangeContext<'_>, _: Size) -> Result<(), RuntimeError> {
        self.help.arrange(cx, 0)
    }

    fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(space.width().unwrap_or(270.).min(270.), 126.)?)
    }

    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let w = p.size().width() / 3.;
        let h = p.size().height() / 3.;
        if w < 4. || h < 4. {
            return Ok(());
        }
        for (index, label) in ["NW", "N", "NE", "W", "N", "E", "SW", "S", "SE"]
            .into_iter()
            .enumerate()
        {
            let rect = Rect::new(
                (index % 3) as f32 * w + 1.,
                (index / 3) as f32 * h + 1.,
                w - 2.,
                h - 2.,
            )?;
            let (fill, ink) = if self.help.hovered() == Some(&index) {
                (ColorRole::PrimaryContainer, ColorRole::OnPrimaryContainer)
            } else {
                (ColorRole::SurfaceContainer, ColorRole::OnSurface)
            };
            p.fill_shape(rect, Shape::rounded(4.into()), p.color(fill))?;
            let text = p.text(label, None, TextStyle::Body)?;
            let size = text.size();
            if size.width() <= rect.width() && size.height() <= rect.height() {
                text.paint(
                    p,
                    rect.center()
                        .offset(-size.width() / 2., -size.height() / 2.)?,
                    p.color(ink),
                )?;
            }
        }
        Ok(())
    }
}

/// One large anchor whose help shows on the compass side the pointer chose.
fn tooltip_sides() -> Result<Element, RuntimeError> {
    Ok(section(
        "tooltip-sides",
        "Where help appears",
        [
            intro(
                "sides-help",
                "Rest the pointer on a tile for half a second. The letters show the preferred side. The center prefers north. If space is tight, help opens on another side. Move to another tile to try a different side.",
            ),
            Element::new(
                "sides-target",
                HelpCompass {
                    help: PartTooltip::new().shadow_role(pert_ui::Shadow::POPUP, ColorRole::Shadow),
                    anchor: None,
                },
            ),
        ],
    ))
}

// The gallery plays the application: it owns the task and publishes each step.
// The live bar starts idle, so the page schedules nothing until Start is pressed.
pub(crate) fn progress(ui: &Runtime) -> Result<Element, RuntimeError> {
    const STEPS: u64 = 4;
    let status = ui.signal(ProgressStatus::Idle);
    let done = ui.signal(0_u64);
    let motion = ui.ui_settings().motion_binding()?;
    let caption = ReadSignal::combine((&status, &done, &motion), |(status, done, motion)| {
        let reduced = *motion == MotionPreference::Reduced;
        match status {
            ProgressStatus::Idle => "Idle. Nothing is scheduled.".to_owned(),
            ProgressStatus::Indeterminate if reduced => {
                "Running, extent unknown. Still under reduced motion (Settings › Motion › Full to animate).".to_owned()
            }
            ProgressStatus::Indeterminate => "Running, extent unknown. Animating.".to_owned(),
            ProgressStatus::Determinate(_) if reduced => format!(
                "Step {done} of {STEPS}. Still under reduced motion (Settings › Motion › Full to animate)."
            ),
            ProgressStatus::Determinate(_) => {
                format!("Step {done} of {STEPS}. The bar is still; only the spinner ticks.")
            }
            ProgressStatus::Succeeded => "Succeeded.".to_owned(),
            ProgressStatus::Failed(_) => "Failed where it was.".to_owned(),
            ProgressStatus::Cancelled(_) => "Cancelled where it was.".to_owned(),
            _ => String::new(),
        }
    })?;
    // The spinner follows a plain flag, which the gallery keeps in step with the
    // task: it spins exactly while the status says the task is running.
    let busy = status.map(|status| status.is_running())?;
    let always = ui.signal(false);
    let spinner_caption = ReadSignal::combine((&always, &motion), |(always, motion)| {
        if !*always {
            "Idle. Nothing is scheduled.".to_owned()
        } else if *motion == MotionPreference::Reduced {
            "Still under reduced motion (Settings › Motion › Full to animate).".to_owned()
        } else {
            "Ticking every 100 ms.".to_owned()
        }
    })?;
    // Each action reads the steps done and the current status, so ending the
    // task keeps the fraction it reached.
    let action =
        |key: &str, title: &str, next: fn(u64, ProgressStatus) -> (ProgressStatus, u64)| {
            let (status, done) = (status.clone(), done.clone());
            Element::new(
                key,
                Button::new(title, move |_| {
                    let (next_status, next_done) = next(done.get()?, status.get()?);
                    done.set(next_done)?;
                    status.set(next_status)
                }),
            )
        };
    // A status the page never changes is described, not bound.
    let fixed = |key: &str, title: &str, help: &str, value: ProgressStatus| {
        let field = Field::new(Element::new(format!("{key}-bar"), ProgressBar::new(value)))
            .label(title)
            .help(help);
        Element::new(
            key,
            if matches!(value, ProgressStatus::Failed(_)) {
                field.status(FieldStatus::error("The disk is full"))
            } else {
                field
            },
        )
    };
    Ok(page([
        crate::pages::bench::progress(ui)?,
        section(
            "progress-states",
            "Every status that does not animate",
            [
                Element::new(
                    "progress-grid",
                    Grid::equal(
                        std::num::NonZeroU16::new(2).unwrap_or(std::num::NonZeroU16::MIN),
                        Length::from(240),
                        [
                fixed(
                    "progress-idle",
                    "Idle",
                    "An empty track.",
                    ProgressStatus::Idle,
                ),
                fixed(
                    "progress-partial",
                    "Determinate",
                    "Three of eight steps, drawn where it is.",
                    ProgressStatus::of(3, 8),
                ),
                fixed(
                    "progress-succeeded",
                    "Succeeded",
                    "A full track in the Success role.",
                    ProgressStatus::Succeeded,
                ),
                fixed(
                    "progress-failed",
                    "Failed",
                    "A full track in the Error role, for a fraction nobody knows. The reason is the application's to present.",
                    ProgressStatus::Failed(None),
                ),
                fixed(
                    "progress-failed-partial",
                    "Failed at three of eight",
                    "The track filled to the fraction the task reached, in the Error role.",
                    ProgressStatus::Failed(ProgressStatus::of(3, 8).fraction()),
                ),
                fixed(
                    "progress-cancelled",
                    "Cancelled",
                    "A full track in the Muted role.",
                    ProgressStatus::Cancelled(None),
                ),
                fixed(
                    "progress-cancelled-partial",
                    "Cancelled at three of eight",
                    "The track filled to the fraction the task reached, in the Muted role.",
                    ProgressStatus::Cancelled(ProgressStatus::of(3, 8).fraction()),
                ),
                        ],
                    )?
                    .column_gap(MetricRole::SectionGap)
                    .row_gap(MetricRole::ItemGap),
                ),
            ],
        ),
        section(
            "progress-live",
            "A task the application drives",
            [
                intro(
                    "progress-help",
                    "Start shows activity with no known extent, the only status that animates. Step reports a known fraction, which the bar draws without scheduling anything; the spinner beside the caption ticks while the task runs. Ending the task, hiding this tab or switching pages stops the animation.",
                ),
                Element::new(
                    "progress-live-field",
                    Field::new(Element::new(
                        "progress-live-bar",
                        ProgressBar::bound(status.read_only()),
                    ))
                    .label("Export"),
                ),
                Element::new(
                    "progress-caption-row",
                    Row::new([
                        Element::new("progress-spinner", Spinner::bound(busy)),
                        Element::new("progress-caption", Label::new(caption)),
                    ]),
                ),
                Element::new(
                    "progress-actions",
                    Wrap::new([
                        action("progress-start", "Start", |_, _| {
                            (ProgressStatus::Indeterminate, 0)
                        }),
                        action("progress-step", "Step", |done, _| {
                            let done = (done + 1).min(STEPS);
                            (ProgressStatus::of(done, STEPS), done)
                        }),
                        action("progress-succeed", "Succeed", |done, _| {
                            (ProgressStatus::Succeeded, done)
                        }),
                        action("progress-fail", "Fail", |done, current| {
                            (ProgressStatus::Failed(current.fraction()), done)
                        }),
                        action("progress-cancel", "Cancel", |done, current| {
                            (ProgressStatus::Cancelled(current.fraction()), done)
                        }),
                        action("progress-reset", "Reset", |_, _| (ProgressStatus::Idle, 0)),
                    ]),
                ),
            ],
        ),
        section(
            "spinner-section",
            "A spinner for places too small for a bar",
            [
                intro(
                    "spinner-help",
                    "Eight fixed dots whose brightness travels around the ring, one step every 100 milliseconds. The spinner above follows the task; this one has its own switch. Resting, it draws nothing and keeps its place, so the text beside it never moves.",
                ),
                Element::new(
                    "spinner-row",
                    Row::new([
                        Element::new("spinner-demo", Spinner::bound(always.read_only())),
                        Element::new("spinner-toggle", Toggle::new(always.clone(), "Busy")),
                    ]),
                ),
                Element::new(
                    "spinner-caption",
                    Label::new(spinner_caption).style(TextStyle::Caption),
                ),
            ],
        ),
        clock(ui),
    ]))
}

/// An application timer: `Runtime::start_interval` ticks once a second until
/// stopped, also while focus is elsewhere or the window is hidden, and only
/// while it runs does the gallery schedule anything.
fn clock(ui: &Runtime) -> Element {
    let ticks = ui.signal(0_u64);
    let timer = Rc::new(RefCell::new(None::<IntervalTimer>));
    let (counter, running) = (ticks.clone(), timer.clone());
    let start = Button::new("Start the clock", move |cx| {
        if running.borrow().is_some() {
            return Ok(());
        }
        let (counter, running) = (counter.clone(), running.clone());
        cx.defer(move |ui| {
            // A second Start queued before this task ran finds the clock
            // running and starts nothing.
            if running.borrow().is_some() {
                return Ok(());
            }
            let started = ui.start_interval(std::time::Duration::from_secs(1), move |_| {
                counter.update(|ticks| *ticks += 1)
            })?;
            *running.borrow_mut() = Some(started);
            Ok(())
        })?;
        Ok(())
    });
    let stop = Button::new("Stop", move |_| {
        if let Some(timer) = timer.borrow_mut().take() {
            timer.cancel();
        }
        Ok(())
    });
    let shown = ticks.map(|ticks| format!("Ticks: {ticks}"));
    section(
        "clock-section",
        "An application timer",
        [
            intro(
                "clock-help",
                "Start the clock: a timer the application owns ticks once a second, also while another control has focus or the window is hidden, until you stop it. It is not a component's, so cancelled input and focus loss leave it running.",
            ),
            Element::new(
                "clock-row",
                Row::new([
                    Element::new("clock-start", start),
                    Element::new("clock-stop", stop),
                    match shown {
                        Ok(text) => Element::new("clock-ticks", Label::new(text)),
                        Err(error) => label("clock-ticks", error.to_string()),
                    },
                ]),
            ),
        ],
    )
}

// The application owns the rules: the library only presents what is published.
pub(crate) fn adaptive_form(ui: &Runtime) -> Result<Element, RuntimeError> {
    let profile = Form::new([
        Element::new(
            "name-field",
            Field::new(Element::new(
                "name",
                TextField::new(ui.signal("Ada".to_owned())),
            ))
            .label("Name")
            .help("Keep typing while resizing this panel."),
        ),
        Element::new(
            "city-field",
            Field::new(Element::new(
                "city",
                TextField::new(ui.signal("Stockholm".to_owned())),
            ))
            .label("City"),
        ),
        Element::new(
            "count-field",
            Field::new(Element::new("count", IntegerInput::new(ui.signal(3))))
                .label("Copies")
                .help("A draft saves on Enter or focus loss."),
        ),
        Element::new(
            "notes-field",
            Field::new(Element::new(
                "notes",
                TextArea::new(
                    ui.signal("Bring the Amiga 500 and a box of blank disks.".to_owned()),
                ),
            ))
            .label("Notes"),
        ),
    ]);
    Ok(page([frame(
        "form-example",
        "A form in a panel",
        [
            intro(
                "form-help",
                "Drag the divider: fields use the panel width to choose columns. Narrow panels scroll instead of shrinking controls below a usable width. Labels and messages stay with their control.",
            ),
            stage(
                "form-stage",
                360,
                Element::new(
                    "form-split",
                    SplitPane::new(
                        SplitAxis::LeftRight,
                        Element::new(
                            "profile-viewport",
                            ScrollArea::new(Element::new("profile", profile))
                                .axes(ScrollAxes::Both),
                        ),
                        Element::new(
                            "explanation",
                            Label::new(
                                "The form adapts to its allocation, independently of the window.",
                            ),
                        ),
                    )
                    .sizing(SplitSizing::ratio(0.75)?),
                ),
            ),
        ],
    )]))
}

pub(crate) fn field_status(ui: &Runtime) -> Result<Element, RuntimeError> {
    let form = FormFields::new(ui);
    let name = ui.signal(String::new());
    let notes = ui.signal("Test the fast loader on a stock 1541.".to_owned());
    let name_status = form.field("name")?;
    let notes_status = form.field("notes")?;
    let outcome = ui.signal("Press Check to apply the application's rules.".to_owned());
    let (check_form, check_name, check_notes) = (form.clone(), name.clone(), notes.clone());
    let (check_name_status, check_notes_status) = (name_status.clone(), notes_status.clone());
    let check_outcome = outcome.clone();
    let (clear_name_status, clear_notes_status) = (name_status.clone(), notes_status.clone());
    let clear_outcome = outcome.clone();
    Ok(page([
        section(
            "field-status-page",
            "Label, help and status around any control",
            [Element::new(
                "field-status-form",
                Column::new([
                    intro(
                        "field-status-help",
                        "A Field wraps one control. The application checks its own rules and publishes a status; an error outlines the control, replaces the help line and receives focus.",
                    ),
                    Element::new(
                        "name-status-field",
                        Field::new(Element::new("status-name", TextField::new(name)))
                            .label("Name")
                            .help("Required. Leave it empty and press Check.")
                            .form(&name_status),
                    ),
                    Element::new(
                        "notes-status-field",
                        Field::new(Element::new("status-notes", TextArea::new(notes)))
                            .label("Notes")
                            .help("More than 40 characters produces a warning.")
                            .form(&notes_status),
                    ),
                    Element::new(
                        "field-status-actions",
                        Wrap::new([
                            Element::new(
                                "check-fields",
                                Button::new("Check", move |cx| {
                                    check_name_status.set(
                                        if check_name.get()?.trim().is_empty() {
                                            FieldStatus::error("A name is required")
                                        } else {
                                            FieldStatus::Normal
                                        },
                                    )?;
                                    check_notes_status.set(
                                        if check_notes.get()?.chars().count() > 40 {
                                            FieldStatus::warning(
                                                "Long notes are truncated in lists",
                                            )
                                        } else {
                                            FieldStatus::Normal
                                        },
                                    )?;
                                    let summary = check_form.summary().get()?;
                                    check_outcome.set(format!(
                                        "{} error(s), {} warning(s)",
                                        summary.errors(),
                                        summary.warnings()
                                    ))?;
                                    check_form.focus_first_error(cx).map(|_| ())
                                }),
                            ),
                            Element::new(
                                "clear-fields",
                                Button::new("Clear status", move |_| {
                                    clear_name_status.clear()?;
                                    clear_notes_status.clear()?;
                                    clear_outcome.set("Status cleared.".to_owned())
                                }),
                            ),
                        ]),
                    ),
                    Element::new("field-status-outcome", Label::new(outcome.read_only())),
                ]),
            )],
        ),
        every_field_status(ui)?,
    ]))
}

/// The four statuses side by side at rest, each as an application would
/// publish it for the value its field holds.
fn every_field_status(ui: &Runtime) -> Result<Element, RuntimeError> {
    // A fixed width each, so the four line up and reflow in a narrow window.
    let width = SizeLimits::new(Size::new(208., 0.)?, Constraints::new(Some(208.), None)?)?;
    let field = |key: &str, title: &str, value: &str, status: FieldStatus| {
        Container::new(Element::new(
            key,
            Field::new(Element::new(
                "input",
                TextField::new(ui.signal(value.to_owned())),
            ))
            .label(title)
            .help("Help says what belongs here.")
            .status(status),
        ))
        .size_limits(width)
        .key(format!("{key}-cell"))
    };
    Ok(section(
        "every-status",
        "Every status at rest",
        [
            intro(
                "every-status-help",
                "The application sets a field's status, typically from its own validation: a warning for a value it saves anyway, an error for one it will not save, and pending while a check runs. The message takes the help line's place. These fields keep a fixed status whatever is typed.",
            ),
            Element::new(
                "statuses",
                Wrap::new([
                    field("normal", "Normal", "Ada", FieldStatus::Normal),
                    field(
                        "warning",
                        "Warning",
                        "A rather long note",
                        FieldStatus::warning("Long notes are cut in lists"),
                    ),
                    field(
                        "error",
                        "Error",
                        "",
                        FieldStatus::error("A name is required"),
                    ),
                    field(
                        "pending",
                        "Pending",
                        "admin",
                        FieldStatus::pending("Checking the name"),
                    ),
                ])
                .gap(MetricRole::SectionGap),
            ),
        ],
    ))
}

// Swatches present colors the gallery owns; the hex field parses with
// `Color::from_hex`, saves the canonical text and applies it on Enter.
pub(crate) fn colors(ui: &Runtime) -> Result<Element, RuntimeError> {
    let parse = |text: &str| Color::from_hex(text.trim()).map_err(|error| error.to_string());
    let initial = Color::from_srgb8(0x20, 0x90, 0xa0, 0xcc);
    let color = ui.signal(initial);
    let hex = ui.signal(initial.to_hex());
    let channels = color.map(|color| describe_color(*color))?;
    let activations = ui.signal("Activate the swatch with a click, Enter or Space.".to_owned());
    let apply_color = color.clone();
    let activated = activations.clone();
    let edits = ui.signal("No committed picker edit yet.".to_owned());
    let reported = edits.clone();
    let mut committed = 0;
    let mut count = 0_u32;
    let swatch = |key: &str, bytes: [u8; 4], name: &str| {
        let [r, g, b, a] = bytes;
        Element::new(
            key,
            ColorSwatch::new(Color::from_srgb8(r, g, b, a)).name(name),
        )
    };
    let accent = ui.signal(Color::from_srgb8(0xe0, 0x60, 0x20, 0xff));
    let named = named_colors(ui, &color, &hex)?;
    let picked_hex = hex.clone();
    Ok(page([
        section(
            "picker",
            "Pick a color, or type its code",
            [
                intro(
                    "picker-help",
                    "Drag in the area or along a strip, or type #rgb, #rgba, #rrggbb or #rrggbbaa and press Enter: the swatch and the readout show the saved color. Escape cancels a drag. Arrow keys step a focused part, Shift steps finer. Drag to black and back: the hue stays. Each committed picker edit is reported below the readout, as an application would record it for undo; typing a code is the application's own write and is not. A code that does not parse is refused with the reason.",
                ),
                Element::new(
                    "picker-inline",
                    ColorPicker::new(color.clone())
                        .alpha(true)
                        .name("Chosen color")
                        .on_change(move |_, written| {
                            committed += 1;
                            // The field shows the code of what the picker saved.
                            picked_hex.set(written.to_hex())?;
                            reported.set(format!(
                                "Committed edit {committed}: {}",
                                written.to_hex()
                            ))
                        }),
                ),
                label(
                    "hex-caption",
                    "A text field and a swatch of the application's own, bound to the same color:",
                ),
                Element::new(
                    "hex-row",
                    Wrap::new([
                        Element::new(
                            "hex-field",
                            TextField::new(hex.clone())
                                .normalize(move |text| {
                                    parse(&text)
                                        .map(Color::to_hex)
                                        .map_err(InputRejection::new)
                                })
                                .on_save(move |_, text| {
                                    if let Ok(parsed) = parse(text) {
                                        apply_color.set(parsed)?;
                                    }
                                    Ok(())
                                }),
                        ).with_label("Hexadecimal color"),
                        Element::new(
                            "hex-swatch",
                            ColorSwatch::bound(color.read_only())
                                .name("Chosen color")
                                .on_activate(move |_| {
                                    count += 1;
                                    activated.set(format!(
                                        "Activated {count} time(s); an application would open its color picker here."
                                    ))
                                }),
                        ),
                    ]),
                ),
                Element::new("hex-channels", Label::new(channels)),
                Element::new("picker-edits", Label::new(edits.read_only())),
                Element::new("hex-activations", Label::new(activations.read_only())),
            ],
        ),
        section(
            "picker-popover",
            "A color picker in a popover opened from its swatch",
            [Element::new(
                "accent",
                ColorPicker::new(accent).name("Accent color").into_popover(),
            )],
        ),
        section(
            "swatches",
            "Swatches show translucent colors over a checkerboard",
            [Element::new(
                "swatch-row",
                Wrap::new([
                    swatch("swatch-opaque", [0x20, 0x90, 0xa0, 0xff], "Opaque teal"),
                    swatch("swatch-half", [0xff, 0x88, 0x00, 0x80], "Half-transparent orange"),
                    swatch("swatch-faint", [0xff, 0xff, 0xff, 0x33], "Faint white"),
                    swatch("swatch-clear", [0, 0, 0, 0], "Fully transparent"),
                ]),
            )],
        ),
        named,
    ]))
}

/// Named colors offered by the quick pick, with the kind each row shows.
const NAMED_COLORS: [(&str, &str, [u8; 3]); 7] = [
    ("tomato", "Tomato", [0xff, 0x63, 0x47]),
    ("gold", "Gold", [0xff, 0xd7, 0x00]),
    ("coral", "Coral", [0xff, 0x7f, 0x50]),
    ("teal", "Teal", [0x00, 0x80, 0x80]),
    ("steel-blue", "Steel blue", [0x46, 0x82, 0xb4]),
    ("slate", "Slate gray", [0x70, 0x80, 0x90]),
    ("silver", "Silver", [0xc0, 0xc0, 0xc0]),
];

/// A nonmodal quick pick over named colors that sets the chosen color, with
/// one disabled row whose choice is refused with a message.
fn named_colors(
    ui: &Runtime,
    color: &Signal<Color>,
    hex: &Signal<String>,
) -> Result<Element, RuntimeError> {
    let picker = QuickPickController::new(ui);
    let status = ui.signal("No named color chosen yet.".to_owned());
    let (opener, chosen, text, report) =
        (picker.clone(), color.clone(), hex.clone(), status.clone());
    let kind = |name: &str| match name {
        "tomato" | "gold" | "coral" => "Warm",
        "teal" | "steel-blue" => "Cool",
        _ => "Neutral",
    };
    let items = move || {
        let mut items: Vec<PickItem> = NAMED_COLORS
            .iter()
            .map(|(key, name, [r, g, b])| {
                PickItem::new(*key, *name)
                    .detail(Color::from_srgb8(*r, *g, *b, 0xff).to_hex())
                    .kind(kind(key))
            })
            .collect();
        items.push(
            PickItem::new("ultraviolet", "Ultraviolet")
                .detail("outside sRGB")
                .kind("Unavailable")
                .disabled(true),
        );
        items
    };
    let quick = QuickPick::new(
        picker,
        Element::new(
            "named-open",
            Button::new("Pick a named color…", move |_| opener.open(items())),
        ),
        move |_, item| {
            let Some((_, name, [r, g, b])) = NAMED_COLORS.iter().find(|(key, ..)| *key == item.key)
            else {
                return Ok(PickChoice::Refused(format!(
                    "{} cannot be shown on this display.",
                    item.label
                )));
            };
            let picked = Color::from_srgb8(*r, *g, *b, 0xff);
            chosen.set(picked)?;
            text.set(picked.to_hex())?;
            report.set(format!("Chose {name}."))?;
            Ok(PickChoice::Done)
        },
    )
    .nonmodal()
    .name("Named colors")
    .list_name("Colors")
    .placeholder("Type a color name")
    .empty_text("No color with that name");
    Ok(section(
        "named-colors",
        "A quick pick over named colors",
        [
            intro(
                "named-help",
                "Open the nonmodal picker, type to filter, move with Up and Down and press Enter, or click a row. Each row shows its hexadecimal value and its kind. Ultraviolet is disabled: choosing it is refused with a message and the picker stays open.",
            ),
            Element::new("named-picker", quick),
            Element::new("named-status", Label::new(status.read_only())),
        ],
    ))
}

fn describe_color(color: Color) -> String {
    let [r, g, b, a] = color.to_srgb8();
    format!(
        "sRGB bytes {r}, {g}, {b}, alpha {a}; linear {:.4}, {:.4}, {:.4}, alpha {:.4}",
        color.red(),
        color.green(),
        color.blue(),
        color.alpha()
    )
}
/// A parameter value as the undo log names it.
fn plain(value: &AnyValue) -> String {
    match value {
        AnyValue::Continuous(value) => format!("{value:.2}"),
        AnyValue::Stepped(value) => value.to_string(),
        AnyValue::Boolean(true) => "on".to_owned(),
        AnyValue::Boolean(false) => "off".to_owned(),
        AnyValue::Choice(choice) => choice.as_str().to_owned(),
    }
}
/// A control under the name it has in code, so that a card reads as a
/// comparison of the controls that edit one parameter.
fn named(kind: &str, control: Element) -> Element {
    Column::new([
        Label::new(kind)
            .style(TextStyle::MonospaceCaption)
            .color_role(ColorRole::Muted)
            .key("kind"),
        control,
    ])
    .key(format!("as-{}", kind.to_lowercase()))
}
/// Where a quarter, half and three quarters of the track land, which shows
/// what the parameter's mapping does.
fn travel(parameter: &Parameter<f32>, unit: &str) -> Result<Element, RuntimeError> {
    let spec = parameter.spec()?;
    let mut at = Vec::new();
    for position in [0.25_f32, 0.5, 0.75] {
        let value = spec.denormalize(NormalizedValue::try_from(position)?);
        at.push(if value >= 100.0 {
            format!("{value:.0}{unit}")
        } else {
            format!("{value:.1}{unit}")
        });
    }
    Ok(label(
        "travel",
        format!(
            "A quarter, half and three quarters along the track: {}.",
            at.join(", ")
        ),
    ))
}
fn power_card(parameter: &Parameter<f32>) -> Result<Element, RuntimeError> {
    Ok(section(
        "power",
        "Continuous (power)",
        [
            intro(
                "family-help",
                "Drive runs from 0 to 10 with a power mapping, which gives the low end more of the track; a logarithmic mapping cannot, since its range may not include zero.",
            ),
            travel(parameter, "")?,
            named(
                "Slider",
                Slider::new(parameter.clone())
                    .show_value(true)
                    .key("slider"),
            ),
            named(
                "InlineSlider",
                InlineSlider::new(parameter.clone())
                    .label("Drive")
                    .key("inline"),
            ),
        ],
    ))
}
fn logarithmic_card(parameter: &Parameter<f32>) -> Result<Element, RuntimeError> {
    Ok(section(
        "continuous",
        "Continuous (logarithmic)",
        [
            intro(
                "family-help",
                "Cutoff runs from 20 Hz to 20 kHz with a logarithmic mapping: equal distances along the track multiply the frequency by the same factor.",
            ),
            travel(parameter, " Hz")?,
            named(
                "Slider",
                Slider::new(parameter.clone())
                    .show_value(true)
                    .unit("Hz")
                    .key("slider"),
            ),
            named(
                "InlineSlider",
                InlineSlider::new(parameter.clone())
                    .label("Cutoff")
                    .unit("Hz")
                    .key("inline"),
            ),
        ],
    ))
}
fn stepped_card(parameter: &Parameter<i64>) -> Element {
    section(
        "stepped",
        "Stepped",
        [
            intro(
                "family-help",
                "Voices takes whole numbers from 1 to 16, and every control steps by one.",
            ),
            named(
                "IntegerInput",
                IntegerInput::for_parameter(parameter.clone()).key("field"),
            ),
            named(
                "InlineInteger",
                InlineInteger::for_parameter(parameter.clone())
                    .label("Voices")
                    .stepper(true)
                    .key("inline"),
            ),
        ],
    )
}
fn boolean_card(parameter: &Parameter<bool>) -> Element {
    section(
        "boolean",
        "Boolean",
        [
            intro(
                "family-help",
                "Bypass is on or off. The inline toggle is the compact form for dense panels and shows an icon, with the name as its tooltip and accessible name.",
            ),
            named(
                "Toggle",
                Toggle::for_parameter(parameter.clone()).key("toggle"),
            ),
            named(
                "Checkbox",
                Checkbox::for_parameter(parameter.clone()).key("checkbox"),
            ),
            named(
                "InlineToggle",
                InlineToggle::for_parameter(parameter.clone())
                    .icon(Icon::Power)
                    .key("inline"),
            ),
        ],
    )
}
fn choice_card(ui: &Runtime, parameter: &Parameter<ChoiceId>) -> Element {
    section(
        "choice",
        "Choice",
        [
            intro(
                "family-help",
                "Waveform is one of three named choices, and each choice carries a description the controls can show.",
            ),
            named(
                "SegmentedControl",
                SegmentedControl::for_parameter(parameter.clone()).key("segments"),
            ),
            named(
                "Select",
                Select::for_parameter(ui, parameter.clone())
                    .key("select")
                    .with_label("Choice"),
            ),
            named(
                "InlineChoice",
                InlineChoice::for_parameter(parameter.clone()).key("inline"),
            ),
        ],
    )
}
