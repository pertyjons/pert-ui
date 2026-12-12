//! Theme, workspace, profiler and debug overlay examples.
pub(crate) mod appearance;
pub(crate) mod desk;
pub(crate) mod gradient_editor;
mod paint_model;
mod paint_widgets;
pub(crate) mod theme_studio;

use crate::gallery::{frame, intro, label, page, panel, section, setting_segments, stage};
use desk::{Edit, Follow, Seeds, ThemeDesk};
use pert_ui::prelude::*;
use pert_ui::{
    DebugOverlay, OpaqueColor, Palette, ProfileSnapshot, SplitAxis, SplitPane, ThemeManager,
    ThemeMode,
};

/// The Violet palette preset used by the theme page and screenshot mode.
pub(crate) const VIOLET_SEED: [f32; 3] = [0.35, 0.06, 0.60];

pub(crate) fn profiling(ui: &Runtime, places: &crate::history::GalleryHistory) -> Element {
    let report = ui.signal(
        "Profiling is enabled. Use another page, then return to see what it did.".to_owned(),
    );
    // Opening the page reads a fresh snapshot, so it shows the work done
    // since the last visit without a press.
    let shown = report.clone();
    places.on_shown("profiling", move |ui| {
        shown.set(profile_report(&ui.profile()))
    });
    let mut controls = [
        ("refresh-profile", "Refresh snapshot", None),
        ("enable-profile", "Enable", Some(true)),
        ("disable-profile", "Pause", Some(false)),
    ]
    .into_iter()
    .map(|(key, title, enabled)| {
        let report = report.clone();
        Element::new(
            key,
            Button::new(title, move |cx| {
                if let Some(enabled) = enabled {
                    cx.set_profiling(enabled)?;
                }
                report.set(profile_report(&cx.profile()))
            }),
        )
    })
    .collect::<Vec<_>>();
    let clear = report.clone();
    controls.push(Element::new(
        "clear-profile",
        Button::new("Clear", move |cx| {
            cx.clear_profile()?;
            clear.set(profile_report(&cx.profile()))
        }),
    ));
    page([section(
        "profiling",
        "UI event and view timings",
        [
            intro(
                "help",
                "Use another page and come back: opening this page reads a fresh snapshot, and Refresh reads another while it stays open. Times are elapsed UI-thread milliseconds, including waiting/preemption. Total includes nested work; Self excludes measured descendants. These are not CPU percentages or GPU timings. Profiling is optional, and nothing is read on a timer.",
            ),
            Element::new("controls", Wrap::new(controls)),
            Element::new(
                "profile-report",
                Label::new(report.read_only()).style(TextStyle::Monospace),
            ),
        ],
    )])
}

/// The development overlay, with a sample that is only wrong on request so the
/// gallery itself stays free of validation issues.
pub(crate) fn debug_overlay(ui: &Runtime) -> Result<Element, RuntimeError> {
    let broken = ui.signal(false);
    let settings = ui.ui_settings();
    let overlay = setting_segments(
        ui,
        "overlay-choice",
        "Debug overlay",
        &settings.debug_overlay_binding()?,
        &[
            (DebugOverlay::Off, "Off"),
            (DebugOverlay::Issues, "Validation issues"),
            (DebugOverlay::Boxes, "Component boxes"),
        ],
        move |overlay| settings.set_debug_overlay(overlay),
    );
    let explain = broken.map(|&broken| {
        if broken {
            "Second overlaps First and Third hangs out below the sample. Both are reported on stderr once and marked while they last; switching the sample back removes the marks on the next paint."
        } else {
            "The sample is arranged correctly, so there is nothing to mark."
        }
        .to_owned()
    })?;
    Ok(page([section(
        "overlay",
        "Drawing development validation in the window",
        [
            intro(
                "help",
                "Choose an overlay, then arrange the sample wrongly to see it marked. The overlay draws into the scene itself and is the same setting as Settings › Debug overlay. Validation issues outlines every component a development check names, in red, and counts markers it cannot place in a badge at the top right. Component boxes outlines each border box in blue and each padded content box in green. Both draw only in builds with debug assertions, and neither schedules frames: the scene is repainted once when the setting or the marked set changes.",
            ),
            overlay,
            Element::new(
                "break",
                Toggle::new(broken.clone(), "Arrange the sample wrongly"),
            ),
            Element::new(
                "sample",
                crate::samples::BrokenLayout::new(
                    broken.read_only(),
                    [
                        Element::new("first", Button::new("First", |_| Ok(()))),
                        Element::new("second", Button::new("Second", |_| Ok(()))),
                        Element::new("third", Button::new("Third", |_| Ok(()))),
                    ],
                ),
            ),
            label("explain", explain),
        ],
    )]))
}
fn profile_report(profile: &ProfileSnapshot) -> String {
    let mut text = format!(
        "Recording: {} | Recent: {} | Evicted samples: {} | Omitted scopes: {}\n\n Calls  Total ms   Self ms    Max ms  Operation / component\n",
        profile.enabled,
        profile.recent.len(),
        profile.dropped_samples,
        profile.dropped_scopes
    );
    for row in profile.stats.iter().take(30) {
        // Each row is formatted into its own string and appended, so building
        // the report has no fallible `write!` step to handle.
        let line = format!(
            "{:>6} {:>9.3} {:>9.3} {:>9.3}  {:?} {} {}\n",
            row.calls,
            row.total.as_secs_f64() * 1000.0,
            row.self_time.as_secs_f64() * 1000.0,
            row.maximum.as_secs_f64() * 1000.0,
            row.operation,
            row.component
                .map_or_else(|| "runtime".into(), |id| format!("#{id}")),
            row.key.chars().take(24).collect::<String>()
        );
        text.push_str(&line);
    }
    text
}

const WORKSPACE_DOCUMENT_HELP: &str = "The encoded document, when it fits here. A host stores it wherever it keeps its settings. A line looks like: entry \"page/sample\" split extent=0.25 rule=\"ratio\"";
/// Capture and restore the gallery's own arrangement, without touching the file
/// system: the document lives in a text area, so the page shows the whole path
/// while the host keeps ownership of where such a document is stored.
///
/// Both buttons defer their work, because a capture wants `&Runtime` and a
/// restore `&mut Runtime`, which no component has during event dispatch. That is
/// the ordinary host pattern: the application runs these around its own
/// lifecycle, not from inside a callback.
///
/// A `TextArea` accepts a bound string only when `TextArea::check` passes, which
/// limits it to `TextEditError::MAX_TEXT_BYTES`. The gallery's own document is
/// larger, so this page keeps the captured text aside and puts it in the editor
/// only when it qualifies: the editor would refuse an oversized binding, keep
/// its previous text and accept no edits until the binding qualifies again.
pub(crate) fn workspace_page(ui: &Runtime) -> Element {
    // The captured document, whatever its size, and the smaller text the editor
    // may hold. Restore prefers what the editor holds, so an edited or
    // hand-written document wins over the last capture.
    let document = ui.signal(String::new());
    let editor = ui.signal(String::new());
    let status = ui.signal("Arrange the sample above, then capture.".to_owned());
    let capture = {
        let (document, editor, status) = (document.clone(), editor.clone(), status.clone());
        Element::new(
            "capture",
            Button::new("Capture", move |cx| {
                let (document, editor, status) = (document.clone(), editor.clone(), status.clone());
                cx.defer(move |ui| {
                    match ui.capture_workspace() {
                        Ok(workspace) => {
                            let text = workspace.encode();
                            let (entries, bytes) = (workspace.len(), text.len());
                            match TextArea::check(&text) {
                                Ok(()) => {
                                    editor.set(text.clone())?;
                                    status.set(format!(
                                        "Captured {entries} entries, {bytes} bytes. Edit below and restore."
                                    ))?;
                                }
                                Err(error) => {
                                    status.set(format!(
                                        "Captured {entries} entries, {bytes} bytes; the field below does not take it ({error}), so the document is kept aside. Restore uses it unless the field below holds a document of its own."
                                    ))?;
                                }
                            }
                            document.set(text)?;
                        }
                        Err(error) => {
                            status.set(format!("Capture failed: {error}"))?;
                        }
                    }
                    Ok(())
                })
                .map(|_| ())
            }),
        )
    };
    let restore = {
        let (document, editor, status) = (document.clone(), editor.clone(), status.clone());
        Element::new(
            "restore",
            Button::new("Restore", move |cx| {
                let (document, editor, status) = (document.clone(), editor.clone(), status.clone());
                cx.defer(move |ui| {
                    let edited = editor.get()?;
                    let text = if edited.trim().is_empty() {
                        document.get()?
                    } else {
                        edited
                    };
                    if text.trim().is_empty() {
                        status.set("Capture first, or write a document below.".to_owned())?;
                        return Ok(());
                    }
                    match crate::workspace::decode(&text) {
                        Err(error) => status.set(format!("Document rejected: {error}"))?,
                        Ok((workspace, _)) => match ui.restore_workspace(&workspace) {
                            Err(error) => status.set(format!("Restore failed: {error}"))?,
                            Ok(report) => status.set(format!(
                                "Applied {}, pending {}, ignored {}, rejected {}.",
                                report.applied().count(),
                                report.pending().count(),
                                report.ignored().count(),
                                report.rejected().count(),
                            ))?,
                        },
                    };
                    Ok(())
                })
                .map(|_| ())
            }),
        )
    };
    let sample = Element::new(
        "sample",
        SplitPane::new(
            SplitAxis::LeftRight,
            Element::new(
                "left",
                Tabs::new([
                    Tab::new(
                        "first",
                        "First",
                        Element::new("first-body", Label::new("Select the other tab.")),
                    ),
                    Tab::new(
                        "second",
                        "Second",
                        Element::new("second-body", Label::new("This selection is captured.")),
                    ),
                ])
                // Every tab strip in the gallery offers detachment.
                .detachable(true),
            ),
            Element::new(
                "right",
                ScrollArea::new(Element::new(
                    "lines",
                    Column::new((0..24).map(|line| {
                        Element::new(format!("line-{line}"), Label::new(format!("Line {line}")))
                    })),
                )),
            ),
        ),
    );
    page([frame(
        "workspace-example",
        "Capture and restore",
        [
            Element::new(
                "intro",
                Label::new(
                    "Drag the divider, pick a tab, scroll the list, then capture: the document covers the whole gallery, not only this page. Rearrange the sample and restore to put it back.",
                ),
            ),
            stage("workspace-sample", 200, sample),
            Element::new(
                "actions",
                Row::new([capture, restore]).gap(MetricRole::ItemGap),
            ),
            Element::new("workspace-status", Label::new(status.read_only())),
            Element::new(
                "document-field",
                Field::new(Element::new("document", TextArea::new(editor)))
                    .label("Workspace document")
                    .help(WORKSPACE_DOCUMENT_HELP),
            ),
        ],
    )])
}
pub(crate) fn palette_seeds(ui: &Runtime, desk: &ThemeDesk) -> Result<Element, AppError> {
    // The controls' own values, which follow the seeds the desk undoes.
    let start = Seeds::built_in();
    let primary = ui.signal(start.primary);
    let secondary = ui.signal(start.secondary);
    let use_secondary = ui.signal(start.use_secondary);
    // Linear RGB seeds; Blue restores the built-in palettes. Red sits near the
    // Error hue on purpose, to show what luminance contrast does not measure.
    let seeds = [
        ("seed-blue", "Blue (built in)", None),
        ("seed-red", "Red", Some([0.70, 0.04, 0.03])),
        ("seed-green", "Green", Some([0.03, 0.45, 0.15])),
        ("seed-violet", "Violet", Some(VIOLET_SEED)),
        ("seed-gray", "Gray", Some([0.20, 0.20, 0.20])),
    ]
    .map(|(key, name, seed)| -> Result<Element, AppError> {
        let desk = desk.clone();
        // The tile shows the seed itself, so the choice is seen before it is made.
        let shown = match seed {
            Some([red, green, blue]) => Color::from_linear(red, green, blue, 1.0)?,
            None => start.primary,
        };
        let tile = SizeLimits::new(
            Size::new(64.0, 36.0)?,
            Constraints::new(Some(64.0), Some(36.0))?,
        )?;
        let swatch = Element::new(
            key,
            ColorSwatch::new(shown).name(name).on_activate(move |cx| {
                let seed = seed
                    .map(|[red, green, blue]| Color::from_linear(red, green, blue, 1.0))
                    .transpose()
                    .map_err(ApplicationError::new)?;
                let seeds = desk.seeds().clone();
                desk.edit(cx.now(), Edit::Once, |theme| {
                    let built_in = Seeds::built_in();
                    seeds.set_changed(Seeds {
                        primary: seed.unwrap_or(built_in.primary),
                        secondary: seeds.get()?.secondary,
                        use_secondary: false,
                    })?;
                    match seed {
                        Some(seed) => apply_seeds(theme, seed, None),
                        None => {
                            theme.set_palette(ThemeMode::Dark, Palette::dark())?;
                            theme.set_palette(ThemeMode::Light, Palette::light())?;
                            Ok(())
                        }
                    }
                })
            }),
        );
        Ok(Column::new([
            Container::new(swatch).size_limits(tile).key("tile"),
            Label::new(name).style(TextStyle::Caption).key("name"),
        ])
        .gap(MetricRole::ItemGap)
        .align(Align::Center)
        .key(format!("{key}-choice")))
    })
    .into_iter()
    .collect::<Result<Vec<_>, _>>()?;
    // Every change of the seeds applies them, so there is nothing to confirm.
    let apply = {
        let (desk, primary, secondary, use_secondary) = (
            desk.clone(),
            primary.clone(),
            secondary.clone(),
            use_secondary.clone(),
        );
        move |cx: &EventContext, step: &str| {
            let seeds = Seeds {
                primary: primary.get()?,
                secondary: secondary.get()?,
                use_secondary: use_secondary.get()?,
            };
            let stored = desk.seeds().clone();
            desk.edit(cx.now(), Edit::Commit(step.to_owned()), |theme| {
                stored.set_changed(seeds)?;
                let secondary = seeds.use_secondary.then_some(seeds.secondary);
                apply_seeds(theme, seeds.primary, secondary)
            })
        }
    };
    let follow = {
        let (primary, secondary, use_secondary) =
            (primary.clone(), secondary.clone(), use_secondary.clone());
        move |_: &mut EventContext, seeds: &Seeds| {
            primary.set_changed(seeds.primary)?;
            secondary.set_changed(seeds.secondary)?;
            use_secondary.set_changed(seeds.use_secondary)?;
            Ok(())
        }
    };
    let (first, second, toggled) = (apply.clone(), apply.clone(), apply);
    let custom = [
        label("primary-seed-label", "Your color"),
        Element::new(
            "primary-seed",
            ColorPicker::new(primary)
                .name("Primary seed")
                .on_change(move |cx, _| first(cx, "primary seed"))
                .into_popover(),
        ),
        Element::new(
            "use-secondary",
            Checkbox::new(use_secondary.clone(), "Second color")
                .on_change(move |cx, _| toggled(cx, "use secondary")),
        ),
        Element::new(
            "secondary-seed",
            ColorPicker::new(secondary)
                .name("Secondary seed")
                .enabled(use_secondary.read_only())
                .on_change(move |cx, _| second(cx, "secondary seed"))
                .into_popover(),
        ),
    ];
    Ok(panel(
        "palette-seeds",
        "Make a theme from one color",
        [
            intro(
                "seeds-help",
                "Both palettes take their hues from the color and keep the built-in contrast. Start from one of these or pick your own; a second color is optional.",
            ),
            Element::new("seeds", Wrap::new(seeds).gap(MetricRole::SectionGap)),
            Follow::new(
                desk.seeds().read_only(),
                Element::new("custom-seeds", Wrap::new(custom)),
                follow,
            )
            .key("seed-controls"),
        ],
    ))
}

pub(crate) fn themes() -> Result<Element, RuntimeError> {
    const SIX: std::num::NonZeroU16 = std::num::NonZeroU16::new(6).unwrap();
    let swatch = |(name, role, on): (&str, ColorRole, ColorRole)| {
        Element::new(
            name,
            Container::new(Element::new("name", Label::new(name).color_role(on)))
                .padding(Length::from(16))
                .background_role(role),
        )
    };
    let roles = [
        ("Primary", ColorRole::Primary, ColorRole::OnPrimary),
        ("Secondary", ColorRole::Secondary, ColorRole::OnSecondary),
        ("Error", ColorRole::Error, ColorRole::OnError),
        ("Warning", ColorRole::Warning, ColorRole::OnWarning),
        ("Info", ColorRole::Info, ColorRole::OnInfo),
        ("Success", ColorRole::Success, ColorRole::OnSuccess),
    ];
    let containers = [
        (
            "Surface container",
            ColorRole::SurfaceContainer,
            ColorRole::OnSurfaceContainer,
        ),
        (
            "Primary container",
            ColorRole::PrimaryContainer,
            ColorRole::OnPrimaryContainer,
        ),
        (
            "Secondary container",
            ColorRole::SecondaryContainer,
            ColorRole::OnSecondaryContainer,
        ),
        (
            "Error container",
            ColorRole::ErrorContainer,
            ColorRole::OnErrorContainer,
        ),
        (
            "Warning container",
            ColorRole::WarningContainer,
            ColorRole::OnWarningContainer,
        ),
        (
            "Info container",
            ColorRole::InfoContainer,
            ColorRole::OnInfoContainer,
        ),
        (
            "Success container",
            ColorRole::SuccessContainer,
            ColorRole::OnSuccessContainer,
        ),
    ];
    Ok(page([
        frame(
            "roles-example",
            "Color roles",
            [
                intro(
                    "roles-help",
                    "Accent fills mark active state and status. Container fills are their static counterparts for noninteractive content.",
                ),
                // Each accent stands above its container, so a column reads
                // as one family; the neutral surface container spans them.
                Element::new(
                    "roles",
                    Grid::equal(
                        SIX,
                        Length::from(96),
                        roles
                            .into_iter()
                            .chain(containers.into_iter().skip(1))
                            .map(swatch)
                            .chain(
                                containers
                                    .into_iter()
                                    .take(1)
                                    .map(|surface| swatch(surface).with_column_span(SIX)),
                            ),
                    )?,
                ),
            ],
        ),
        section(
            "nested-groups",
            "Visible groups",
            [
                Element::new(
                    "nested",
                    Group::titled(
                        "Nested group",
                        label("body", "The border stays visible without focus."),
                    ),
                ),
                Element::new("separator", Divider::new()),
                Element::new(
                    "untitled",
                    Group::new(label("body", "Untitled group with a default frame.")),
                ),
                Element::new(
                    "frameless",
                    Group::new(label("body", "Explicitly frameless group.")).frameless(),
                ),
            ],
        ),
        frame(
            "boundary-example",
            "Boundaries",
            [stage(
                "boundary-demo",
                72,
                Element::new(
                    "boundary",
                    SplitPane::new(
                        SplitAxis::LeftRight,
                        Element::new(
                            "fixed",
                            SplitPane::new(
                                SplitAxis::TopBottom,
                                label("fixed-top", "Fixed boundary below"),
                                label("fixed-bottom", "No grip or resize cursor"),
                            )
                            .locked(),
                        ),
                        Element::new(
                            "resizable",
                            SplitPane::new(
                                SplitAxis::TopBottom,
                                label("drag-top", "Draggable boundary below"),
                                label("drag-bottom", "Grip and resize cursor at rest"),
                            ),
                        ),
                    ),
                ),
            )],
        ),
        label(
            "intro",
            "Choose color mode and density in the Settings menu and UI zoom at the right of the status bar. Palettes and density overrides are independent. Text size stays readable in Compact; zoom scales the whole interface.",
        ),
    ]))
}

/// Seeds both palettes from `primary` and, when given, `secondary`. The pickers
/// edit without alpha, so their colors stay opaque.
fn apply_seeds(
    theme: &ThemeManager,
    primary: Color,
    secondary: Option<Color>,
) -> Result<(), RuntimeError> {
    let primary = OpaqueColor::try_from(primary).map_err(ApplicationError::new)?;
    let secondary = secondary
        .map(OpaqueColor::try_from)
        .transpose()
        .map_err(ApplicationError::new)?;
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        theme.set_palette(mode, Palette::from_seeds(mode, primary, secondary))?;
    }
    Ok(())
}
