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
use pert_ui_extras::document::{Document, TextDocument};

/// The Violet palette preset used by the theme page and screenshot mode.
pub(crate) const VIOLET_SEED: [f32; 3] = [0.35, 0.06, 0.60];

pub(crate) fn profiling(ui: &Runtime, places: &crate::history::GalleryHistory) -> Element {
    let report = ui.signal(ProfileSnapshot::default());
    // Opening the page reads a fresh snapshot, so it shows the work done
    // since the last visit without a press.
    let shown = report.clone();
    places.on_shown("profiling", move |ui| shown.set(ui.profile()));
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
                report.set(cx.profile())
            }),
        )
    })
    .collect::<Vec<_>>();
    let clear = report.clone();
    controls.push(Element::new(
        "clear-profile",
        Button::new("Clear", move |cx| {
            cx.clear_profile()?;
            clear.set(cx.profile())
        }),
    ));
    page([section(
        "profiling",
        "UI event and view timings",
        [
            intro(
                "help",
                "The longest bar marks the most self time. Total includes nested work. Self excludes measured descendants. Times include waiting on the UI thread. Open this page or refresh to read a snapshot.",
            ),
            Element::new("controls", Wrap::new(controls)),
            Dynamic::new(&report, |_, snapshot| profile_summary(snapshot)).key("snapshot"),
            ScrollArea::new(
                Dynamic::new(report, |_, snapshot| profile_table(snapshot)).key("timings"),
            )
            .axes(ScrollAxes::Horizontal)
            .key("profile-scroll"),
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
const PROFILE_LIMIT: usize = 30;

fn profile_summary(profile: &ProfileSnapshot) -> Element {
    label(
        "profile-report",
        format!(
            "{}  ·  Showing {} of {}  ·  Recent {}  ·  Evicted {}  ·  Omitted scopes {}",
            if profile.enabled {
                "Recording"
            } else {
                "Paused"
            },
            profile.stats.len().min(PROFILE_LIMIT),
            profile.stats.len(),
            profile.recent.len(),
            profile.dropped_samples,
            profile.dropped_scopes
        ),
    )
}

fn profile_table(profile: &ProfileSnapshot) -> Element {
    let Some(top) = profile.stats.first() else {
        return label(
            "profile-empty",
            "No timings yet. Enable recording and refresh.",
        );
    };
    // The runtime sorts aggregates by descending self time. Keep timing
    // columns together and leave long diagnostic keys at the trailing edge.
    let mut cells = Vec::new();
    for (index, title) in [
        "Operation",
        "Self ms",
        "Relative self",
        "Calls",
        "Total ms",
        "Max ms",
        "Component",
    ]
    .into_iter()
    .enumerate()
    {
        cells.push(
            Label::new(title)
                .color_role(ColorRole::Primary)
                .key(format!("heading-{index}")),
        );
    }
    let ms = |time: std::time::Duration| format!("{:.3}", time.as_secs_f64() * 1000.);
    let nanos = |time: std::time::Duration| u64::try_from(time.as_nanos()).unwrap_or(u64::MAX);
    for (i, row) in profile.stats.iter().take(PROFILE_LIMIT).enumerate() {
        let value = |key: &str, text: String| {
            Label::new(text)
                .style(TextStyle::MonospaceCaption)
                .key(format!("{key}-{i}"))
        };
        cells.extend([
            label(&format!("operation-{i}"), format!("{:?}", row.operation)),
            value("self", ms(row.self_time)),
            ProgressBar::new(ProgressStatus::of(
                nanos(row.self_time),
                nanos(top.self_time).max(1),
            ))
            .key(format!("bar-{i}"))
            .with_label("Self time relative to the longest self time"),
            value("calls", row.calls.to_string()),
            value("total", ms(row.total)),
            value("max", ms(row.maximum)),
            value(
                "component",
                row.component
                    .map_or_else(|| "Runtime".into(), |id| format!("#{id} {}", row.key)),
            ),
        ]);
    }
    match Grid::new(
        [
            Track::CONTENT,
            Track::CONTENT,
            Track::fixed(112.into()),
            Track::CONTENT,
            Track::CONTENT,
            Track::CONTENT,
            Track::CONTENT,
        ],
        cells,
    ) {
        Ok(grid) => grid
            .column_gap(MetricRole::SectionGap)
            .row_gap(MetricRole::ItemGap)
            .key("profile-grid"),
        Err(error) => label("profile-error", error.to_string()),
    }
}

fn capture_layout(
    ui: &Runtime,
    editor: &Signal<TextDocument>,
    status: &Signal<String>,
) -> Result<(), RuntimeError> {
    let workspace = match ui.capture_workspace() {
        Ok(workspace) => workspace,
        Err(error) => return status.set(format!("Capture failed: {error}")),
    };
    let text = workspace.encode();
    match TextDocument::new(&text) {
        Ok(document) => {
            editor.set(document)?;
            status.set(format!(
                "Captured {} entries · {} bytes. Restore applies the document below.",
                workspace.len(),
                text.len()
            ))
        }
        Err(error) => status.set(format!("Cannot display capture: {error}")),
    }
}

/// Capture after the gallery has mounted. Revisits preserve edits, including
/// an intentionally empty document. Only Capture replaces the editor again.
pub(crate) fn workspace_page(
    ui: &Runtime,
    places: &crate::history::GalleryHistory,
    can_detach: bool,
) -> Result<Element, crate::GalleryError> {
    let editor = ui.signal(TextDocument::new("").map_err(pert_ui::ApplicationError::new)?);
    let status = ui.signal(String::new());
    {
        let (editor, status) = (editor.clone(), status.clone());
        let first = std::cell::Cell::new(true);
        places.on_shown("workspace", move |ui| {
            if first.replace(false) {
                capture_layout(ui, &editor, &status)?;
            }
            Ok(())
        });
    }
    let capture = {
        let (editor, status) = (editor.clone(), status.clone());
        Button::new("Capture", move |cx| {
            let (editor, status) = (editor.clone(), status.clone());
            cx.defer(move |ui| capture_layout(ui, &editor, &status))
                .map(|_| ())
        })
        .key("capture")
    };
    let restore = {
        let (editor, status) = (editor.clone(), status.clone());
        Element::new(
            "restore",
            Button::new("Restore", move |cx| {
                let (editor, status) = (editor.clone(), status.clone());
                cx.defer(move |ui| {
                    let text = editor.get()?.to_string();
                    match crate::workspace::decode(&text) {
                        Err(error) => status.set(format!("Document rejected: {error}"))?,
                        Ok((workspace, _)) if !can_detach && crate::workspace::needs_separate_windows(&workspace) => {
                            status.set("Document rejected: this layout needs separate windows. Open it in the desktop app.".to_owned())?;
                        }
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
                .detachable(can_detach),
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
    Ok(page([frame(
        "workspace-example",
        "Capture and restore",
        [
            Element::new(
                "intro",
                Label::new(
                    "The first capture includes the whole gallery. Drag the divider or change tabs, then restore. Capture replaces the document with the current layout.",
                ),
            ),
            stage("workspace-sample", 200, sample),
            Element::new(
                "actions",
                Row::new([capture, restore]).gap(MetricRole::ItemGap),
            ),
            Element::new("workspace-status", Label::new(status.read_only())),
            stage(
                "document-field",
                280,
                Document::edit(editor)
                    .style(TextStyle::MonospaceCaption)
                    .line_numbers(true)
                    .highlight_caret_line(true)
                    .key("document")
                    .with_label("Workspace document"),
            ),
        ],
    )]))
}
pub(crate) fn palette_seeds(
    ui: &Runtime,
    desk: &ThemeDesk,
) -> Result<Element, crate::GalleryError> {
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
    .map(
        |(key, name, seed)| -> Result<Element, crate::GalleryError> {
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
                            None => set_palettes(theme, Palette::dark(), Palette::light()),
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
        },
    )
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
    let seeded = |mode| Palette::from_seeds(mode, primary, secondary);
    set_palettes(theme, seeded(ThemeMode::Dark), seeded(ThemeMode::Light))
}

/// Replaces both palettes in one change.
fn set_palettes(theme: &ThemeManager, dark: Palette, light: Palette) -> Result<(), RuntimeError> {
    theme.update_theme(|theme| {
        Ok(theme
            .with_palette(ThemeMode::Dark, dark)
            .with_palette(ThemeMode::Light, light))
    })?;
    Ok(())
}
