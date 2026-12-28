//! Native CLI and headless check runner for the pert-ui component gallery.
use crate::{checks, gallery, live, multi_window, noto_fonts, noto_runtime, pages};
use pert_ui::host::HostIntegration;
use pert_ui::{
    ComponentDetails, DebugMode, EditOutcome, InspectValue, ParameterSnapshot, RuntimeError,
    component::*, parameter::*,
};
use std::{
    collections::BTreeMap, error::Error, ffi::OsString, io::Write, path::PathBuf,
    process::ExitCode, time::Duration,
};

const USAGE: &str = "\
usage: pert-ui-gallery [MODE]

Without a mode, opens the native component gallery. Modes:

  --cpu                            open the native gallery with software
                                   rendering: frames are drawn on the CPU and
                                   no GPU device is created; also combines
                                   with --interaction-check
  --fonts noto|system              select the font source for the native
                                   gallery (default: system; headless checks
                                   and screenshots always use fixed Noto)
  --page KEY                       open the native gallery on a page, e.g. gradients
  --mcp                            serve the native gallery to the MCP client
                                   that started it; also combines with --cpu,
                                   --fonts and --page (needs the mcp feature)
  --headless                       check the parameter, key and inspection
                                   contracts without a window
  --multi-window                   open the three-window fixture
  --live-benchmark                 measure the synthetic static/live workload
                                   headlessly, then check 30 s of quiescence
  --live-smoke                     open the static/live workload for a five-second
                                   native run
  --zoom-benchmark                 measure headless zoom preparation
  --workspace-check-save PATH      save a changed workspace to a new file
  --workspace-check-restore PATH   restore that file and compare the result
  --interaction-check              drive named gallery targets with injected
                                   input in a native window and check each
  --screenshot [--scale N] [--theme NAME] PAGE TARGET PATH
                                   render PAGE (a page key, or - for the first)
                                   headlessly on the CPU at scale N (default 1)
                                   in theme NAME (dark, the default, light,
                                   violet, dracula, nord, code or aqua),
                                   and write a PNG of TARGET: window,
                                   region:X,Y,W,H, path:A/B or key:KEY
  --help                           print this help";

/// Font source selected for the native gallery.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum FontChoice {
    Noto,
    #[default]
    System,
}

/// What one run of the program does.
#[derive(Debug, PartialEq)]
enum Mode {
    Gallery(FontChoice),
    SoftwareGallery(FontChoice),
    Page(String, bool, FontChoice),
    #[cfg(feature = "mcp")]
    Mcp {
        page: Option<String>,
        software: bool,
        fonts: FontChoice,
    },
    Headless,
    MultiWindow,
    LiveBenchmark,
    LiveSmoke,
    ZoomBenchmark,
    WorkspaceSave(PathBuf),
    WorkspaceRestore(PathBuf),
    InteractionCheck,
    SoftwareInteractionCheck,
    Screenshot {
        page: String,
        target: String,
        path: PathBuf,
        scale: f64,
        theme: checks::screenshot::ScreenshotTheme,
    },
    Help,
}

/// Parses the arguments after the program name into exactly one mode.
fn mode(arguments: impl IntoIterator<Item = OsString>) -> Result<Mode, String> {
    let mut arguments = arguments.into_iter();
    let mut chosen: Option<Mode> = None;
    let mut software = false;
    let mut mcp = false;
    let mut fonts: Option<FontChoice> = None;
    while let Some(argument) = arguments.next() {
        let Some(flag) = argument.to_str() else {
            return Err(format!("unexpected argument {argument:?}"));
        };
        let next = match flag {
            "--help" | "-h" => return Ok(Mode::Help),
            "--page" => Mode::Page(
                arguments
                    .next()
                    .and_then(|v| v.into_string().ok())
                    .filter(|v| !v.is_empty() && !v.starts_with("--"))
                    .ok_or("--page requires a page key")?,
                false,
                FontChoice::default(),
            ),
            "--fonts" => {
                if fonts.is_some() {
                    return Err("--fonts given twice".into());
                }
                let value = arguments
                    .next()
                    .and_then(|v| v.into_string().ok())
                    .ok_or("--fonts requires `noto` or `system`")?;
                fonts = Some(match value.as_str() {
                    "noto" => FontChoice::Noto,
                    "system" => FontChoice::System,
                    _ => return Err("--fonts accepts `noto` or `system`".into()),
                });
                continue;
            }
            "--headless" => Mode::Headless,
            "--multi-window" => Mode::MultiWindow,
            "--live-benchmark" => Mode::LiveBenchmark,
            "--live-smoke" => Mode::LiveSmoke,
            "--zoom-benchmark" => Mode::ZoomBenchmark,
            "--interaction-check" => Mode::InteractionCheck,
            "--mcp" => {
                if mcp {
                    return Err("--mcp given twice".into());
                }
                mcp = true;
                continue;
            }
            "--cpu" => {
                if software {
                    return Err("--cpu given twice".into());
                }
                software = true;
                continue;
            }
            "--screenshot" => {
                let mut take = |what: &str| {
                    arguments
                        .next()
                        .ok_or_else(|| format!("--screenshot requires {what}"))
                };
                let mut page = take("a page")?;
                let mut scale = 1.0;
                let mut theme = checks::screenshot::ScreenshotTheme::default();
                let mut seen_scale = false;
                let mut seen_theme = false;
                loop {
                    if page == "--scale" && !seen_scale {
                        scale = take("a scale")?
                            .to_str()
                            .and_then(|text| text.parse::<f64>().ok())
                            .filter(|scale| scale.is_finite() && *scale > 0.0)
                            .ok_or("--scale needs a positive number")?;
                        seen_scale = true;
                    } else if page == "--theme" && !seen_theme {
                        theme = take("a theme")?
                            .to_str()
                            .and_then(checks::screenshot::ScreenshotTheme::named)
                            .ok_or(
                                "--theme accepts dark, light, violet, dracula, nord, code or aqua",
                            )?;
                        seen_theme = true;
                    } else {
                        break;
                    }
                    page = take("a page")?;
                }
                if page.to_str().is_some_and(|page| page.starts_with("--")) {
                    return Err("unknown or repeated screenshot option".into());
                }
                let page = page
                    .into_string()
                    .map_err(|page| format!("unexpected page {page:?}"))?;
                let target = take("a target")?
                    .into_string()
                    .map_err(|target| format!("unexpected target {target:?}"))?;
                Mode::Screenshot {
                    page,
                    target,
                    path: PathBuf::from(take("a file path")?),
                    scale,
                    theme,
                }
            }
            "--workspace-check-save" | "--workspace-check-restore" => {
                // A path need not be valid Unicode.
                let path = PathBuf::from(
                    arguments
                        .next()
                        .ok_or_else(|| format!("{flag} requires a file path"))?,
                );
                if flag == "--workspace-check-save" {
                    Mode::WorkspaceSave(path)
                } else {
                    Mode::WorkspaceRestore(path)
                }
            }
            other => return Err(format!("unknown argument {other}")),
        };
        if chosen.replace(next).is_some() {
            return Err("choose at most one mode".into());
        }
    }
    let font_choice = fonts.unwrap_or_default();
    let selected = match (chosen.unwrap_or(Mode::Gallery(font_choice)), software) {
        (Mode::Gallery(_), false) => Mode::Gallery(font_choice),
        (Mode::Gallery(_), true) => Mode::SoftwareGallery(font_choice),
        (Mode::Page(key, _, _), sw) => Mode::Page(key, sw, font_choice),
        (Mode::InteractionCheck, true) => Mode::SoftwareInteractionCheck,
        (other, false) => other,
        (_, true) => {
            return Err("--cpu applies to the native gallery and --interaction-check".into());
        }
    };
    if fonts.is_some()
        && !matches!(
            selected,
            Mode::Gallery(_) | Mode::SoftwareGallery(_) | Mode::Page(_, _, _)
        )
    {
        return Err("--fonts applies only to the native gallery and --page".into());
    }
    if mcp { served(selected) } else { Ok(selected) }
}

/// The native gallery in `mode`, served to an MCP client.
#[cfg(feature = "mcp")]
fn served(mode: Mode) -> Result<Mode, String> {
    let (page, software, fonts) = match mode {
        Mode::Gallery(fonts) => (None, false, fonts),
        Mode::SoftwareGallery(fonts) => (None, true, fonts),
        Mode::Page(page, software, fonts) => (Some(page), software, fonts),
        _ => return Err("--mcp applies only to the native gallery and --page".into()),
    };
    Ok(Mode::Mcp {
        page,
        software,
        fonts,
    })
}
#[cfg(not(feature = "mcp"))]
fn served(_: Mode) -> Result<Mode, String> {
    Err("--mcp needs a gallery built with the mcp feature".into())
}

struct Readout {
    binding: ReadSignal<ParameterSnapshot<f32>>,
    retained: Option<ParameterSnapshot<f32>>,
}

impl Component for Readout {
    fn update(&mut self, context: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.retained = Some(context.read_paint(&self.binding)?);
        Ok(())
    }
    fn inspect(&self) -> ComponentDetails {
        let mut details = ComponentDetails::default();
        if let Some(snapshot) = self.retained {
            details.properties.insert(
                "base".into(),
                InspectValue::Number(f64::from(snapshot.base)),
            );
            details.properties.insert(
                "effective".into(),
                InspectValue::Number(f64::from(snapshot.effective)),
            );
        }
        details
    }
}

/// Fails with `message` unless `holds`.
fn require(holds: bool, message: impl Into<String>) -> Result<(), Box<dyn Error>> {
    if holds {
        Ok(())
    } else {
        Err(format!("headless contract failed: {}", message.into()).into())
    }
}

/// Two readouts share one parameter; a preview refreshes both, a commit is
/// authoritative, simultaneous keys are tracked and cleared on focus loss, the
/// inspection records the events and nothing stays scheduled. Returns the
/// summary line, or an error naming the first contract that did not hold.
fn headless() -> Result<String, Box<dyn Error>> {
    let mut runtime = noto_runtime();
    runtime.set_debug_mode(DebugMode::Inspect);
    let (amount, _host) = runtime.parameter(
        ParameterId::new(1, 1, "amount")?,
        ParameterSpec::new("Amount", -100.0, 100.0, 0.0)?,
    )?;
    let first = runtime.mount_tree(Element::new(
        "first",
        Readout {
            binding: amount.snapshot(),
            retained: None,
        },
    ))?;
    runtime.mount_tree(Element::new(
        "second",
        Readout {
            binding: amount.snapshot(),
            retained: None,
        },
    ))?;
    runtime.flush(Duration::ZERO)?;

    let revision = amount.snapshot().get()?.revision;
    let edit = runtime.try_event(&first, |context| amount.begin_edit(context, revision))??;
    edit.update(25.0)?;
    edit.update(50.0)?;
    let preview = runtime.flush(Duration::ZERO)?;
    let outcome = edit.commit(50.0)?;
    runtime.flush(Duration::ZERO)?;
    drop(edit);
    require(
        preview.components_updated == 2,
        format!(
            "the preview refreshed {} readouts instead of both",
            preview.components_updated
        ),
    )?;
    require(
        matches!(outcome, EditOutcome::Committed { value, .. } if value == 50.0),
        format!("the commit ended as {outcome:?}"),
    )?;
    let inspection = runtime.inspect();
    for key in ["first", "second"] {
        let base = inspection
            .components
            .iter()
            .find(|component| component.key == key)
            .and_then(|component| component.details.properties.get("base").cloned());
        require(
            base == Some(InspectValue::Number(50.0)),
            format!("readout {key} shows {base:?} after the commit"),
        )?;
    }

    runtime.key_input(KeyCode::KeyA, KeyAction::Press)?;
    runtime.key_input(KeyCode::KeyS, KeyAction::Press)?;
    let keys = runtime.keyboard().pressed().count();
    runtime.clear_focus();
    runtime.flush(Duration::ZERO)?;
    require(keys == 2, format!("{keys} of two held keys were tracked"))?;
    let held = runtime.keyboard().pressed().count();
    require(held == 0, format!("{held} held keys survived focus loss"))?;

    let inspection = runtime.inspect_with(|| {
        BTreeMap::from([(
            "example".into(),
            InspectValue::Text("General parameter controls".into()),
        )])
    });
    require(
        !inspection.events.is_empty(),
        "the inspection recorded no diagnostic events",
    )?;
    let idle = runtime.next_deadline().is_none();
    require(idle, "work is still scheduled after the example")?;
    Ok(format!(
        "Headless gallery: {} controls refreshed for the preview; {outcome:?}; {keys} simultaneous keys; {} diagnostic events; idle = {idle}. Headless mode.",
        preview.components_updated,
        inspection.events.len(),
    ))
}

/// Joins the live producer after the event loop returned, reporting the event
/// loop's error first.
fn joined(
    result: Result<(), Box<dyn Error>>,
    producer: &live::ProducerHandle,
) -> Result<(), Box<dyn Error>> {
    let joined = producer.join();
    result?;
    joined?;
    Ok(())
}

fn live_smoke() -> Result<(), Box<dyn Error>> {
    let producer = live::ProducerHandle::default();
    let thread = producer.clone();
    let result = pert_ui::App::new(
        "pert-ui — Static/live smoke (5 seconds, then idle)",
        move |ui| {
            let (workload, source) = live::Workload::with_thread(ui, true, thread)?;
            ui.mount_tree(workload.element()?)?;
            // The producer thread stops after five seconds and drops its
            // endpoints; the sources observe that and schedule nothing more.
            workload
                .spawn(source, Some(Duration::from_secs(5)))
                .map_err(pert_ui::ApplicationError::new)?;
            Ok(())
        },
    )
    .fonts(noto_fonts())
    .run();
    joined(result.map_err(Into::into), &producer)
}

/// Opens the gallery in a window. `attached` runs once it is mounted.
fn native_gallery(
    software: bool,
    page: Option<String>,
    fonts: FontChoice,
    attached: impl FnOnce(
        &mut pert_ui::Runtime,
        &pert_ui::WidgetId,
    ) -> Result<(), pert_ui::ApplicationError>
    + 'static,
) -> Result<(), Box<dyn Error>> {
    let gallery = gallery::Gallery::new()?;
    let producer = gallery.producer();
    let title = match (software, fonts) {
        (false, FontChoice::System) => "pert-ui — Component gallery",
        (false, FontChoice::Noto) => "pert-ui — Component gallery (Noto fonts)",
        (true, FontChoice::System) => "pert-ui — Component gallery (CPU rendering)",
        (true, FontChoice::Noto) => "pert-ui — Component gallery (CPU rendering, Noto fonts)",
    };
    let font_source = match fonts {
        FontChoice::Noto => noto_fonts(),
        FontChoice::System => pert_ui::system_fonts(),
    };
    let app = pert_ui::App::new(title, move |ui| {
        let root = gallery.mount(ui)?;
        if let Some(key) = page {
            ui.flush(Duration::ZERO)?;
            let target = checks::interaction::page(ui, &root, &key)
                .map_err(|e| pert_ui::ApplicationError::new(std::io::Error::other(e)))?;
            let outcome = ui.reveal(&target)?;
            if !outcome.is_revealed() {
                return Err(
                    pert_ui::ApplicationError::new(std::io::Error::other(format!(
                        "could not reveal {key}: {outcome:?}"
                    )))
                    .into(),
                );
            }
        }
        attached(ui, &root)?;
        Ok(())
    })
    .fonts(font_source)
    .size(pert_ui::Size::new(
        checks::screenshot::WINDOW.0,
        checks::screenshot::WINDOW.1,
    )?)?;
    let app = if software {
        app.software_rendering()
    } else {
        app
    };
    let result = app.run();
    joined(result.map_err(Into::into), &producer)
}

fn run(mode: Mode) -> Result<(), Box<dyn Error>> {
    match mode {
        Mode::Gallery(fonts) => native_gallery(false, None, fonts, |_, _| Ok(())),
        Mode::Page(key, software, fonts) => {
            native_gallery(software, Some(key), fonts, |_, _| Ok(()))
        }
        Mode::SoftwareGallery(fonts) => native_gallery(true, None, fonts, |_, _| Ok(())),
        #[cfg(feature = "mcp")]
        Mode::Mcp {
            page,
            software,
            fonts,
        } => crate::mcp::serve_native(|attach| native_gallery(software, page, fonts, attach)),
        Mode::Headless => {
            let summary = headless()?;
            writeln!(std::io::stdout().lock(), "{summary}")?;
            Ok(())
        }
        Mode::MultiWindow => multi_window::run().map_err(Into::into),
        Mode::LiveBenchmark => live::benchmark(),
        Mode::LiveSmoke => live_smoke(),
        Mode::ZoomBenchmark => pages::layout::zoom_benchmark(),
        Mode::WorkspaceSave(path) => checks::workspace::run(true, &path),
        Mode::WorkspaceRestore(path) => checks::workspace::run(false, &path),
        Mode::InteractionCheck => checks::interaction::run(false),
        Mode::SoftwareInteractionCheck => checks::interaction::run(true),
        Mode::Screenshot {
            page,
            target,
            path,
            scale,
            theme,
        } => {
            let written = checks::screenshot::run(&page, &target, &path, scale, theme)?;
            writeln!(std::io::stdout().lock(), "{written}")?;
            Ok(())
        }
        Mode::Help => {
            writeln!(std::io::stdout().lock(), "{USAGE}")?;
            Ok(())
        }
    }
}

pub(crate) fn run_cli() -> ExitCode {
    let mode = match mode(std::env::args_os().skip(1)) {
        Ok(mode) => mode,
        Err(message) => {
            eprintln!("pert-ui-gallery: {message}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match run(mode) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("pert-ui-gallery: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests;
