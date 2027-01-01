//! The toolbar page: a toolbar, inline controls, a channel strip and a status bar.
use crate::gallery::{frame, intro, page, section};
use pert_ui::component::*;
use pert_ui::parameter::*;
use pert_ui::prelude::*;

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
            Wrap::new([
                InlineSlider::new(pan).label("Pan").key("pan"),
                InlineSlider::new(send).label("Send").key("send"),
                InlineToggle::new(muted.clone(), "Mute")
                    .glyph("M")
                    .key("mute"),
                InlineToggle::new(solo, "Solo").glyph("S").key("solo"),
                InlineSlider::new(level)
                    .label("Level")
                    .format(decibels)
                    .key("level"),
            ])
            .key("strip-row"),
            Label::new(muted.map(|v| format!("Muted: {v}"))?).key("strip-mirror"),
        ],
    ))
}
