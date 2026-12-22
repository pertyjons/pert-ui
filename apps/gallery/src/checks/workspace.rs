//! Two-process native restart check through the same public API as applications.
//!
//! A window the platform reports hidden interrupts the check with that cause.
//! A window minimized on Wayland can go unreported, so the probe also asks
//! for a frame at the presentation rate for as long as it waits, and the
//! [`watchdog`](crate::checks::watchdog) interrupts the check when frames stop
//! arriving for [`STALL_BOUND`]. A window that leaves the screen in the last
//! moments of the wait can still pass: keep it there for the whole run.
use pert_ui::component::*;
use pert_ui::prelude::*;
use pert_ui::{Density, ThemeMode, UiZoom, Workspace, WorkspaceReport, WorkspaceSettings};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    io::{self, Write},
    path::Path,
    rc::Rc,
    time::Duration,
};

type Capture = Rc<RefCell<Option<Result<Workspace, WorkspaceError>>>>;

/// How long the probe waits before it captures the workspace.
const WAIT: Duration = Duration::from_secs(3);
/// How long the watchdog lets the probe go without painting a frame once it
/// has painted one, while the probe asks for frames at the presentation rate.
/// Long enough for a first presentation that compiles its pipelines.
const STALL_BOUND: Duration = Duration::from_secs(2);
/// What the probe prints before the cause of an interruption;
/// `pert-ui-native-checks` matches it.
const INTERRUPTED: &str = "Native restart interrupted:";

struct Finish {
    capture: Capture,
    report: Rc<RefCell<Option<WorkspaceReport>>>,
    painted: Rc<Cell<bool>>,
    /// Tells the stall watchdog of each painted frame; absent without one.
    beat: Option<crate::checks::watchdog::Beat>,
    interrupted: Rc<Cell<bool>>,
    until: Option<Duration>,
    notifier: Option<Notifier>,
}
impl Component for Finish {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        if self.notifier.is_none() {
            self.notifier = Some(cx.notifier());
        }
        if self.interrupted.get() {
            self.notifier
                .as_ref()
                .ok_or(RuntimeError::Unmounted)?
                .request();
        } else if let Some(until) = self.until {
            if cx.now() < until {
                // A due deadline repaints, so this paints a frame at every
                // presentation interval: the frames that stop arriving are
                // how an unreported minimize shows.
                cx.animate()?;
                cx.wake_after(until - cx.now())?;
            } else {
                self.notifier
                    .as_ref()
                    .ok_or(RuntimeError::Unmounted)?
                    .request();
            }
        } else {
            self.until = Some(cx.now().checked_add(WAIT).ok_or(RuntimeError::Exhausted)?);
            cx.animate()?;
            cx.wake_after(WAIT)?;
        }
        Ok(())
    }
    fn paint(&self, _: &mut Painter) -> Result<(), DrawError> {
        self.painted.set(true);
        if let Some(beat) = &self.beat {
            beat.frame();
        }
        Ok(())
    }
    // Laid over the gallery as a second root: pointer input passes through to
    // the gallery, and the overlap is intended.
    fn hit_test(&self, _: Point) -> bool {
        false
    }
    fn inspect(&self) -> ComponentDetails {
        let mut details = ComponentDetails::default();
        details.validation.overlap = OverlapPolicy::Allow;
        details
    }
    fn deliver_notifications(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        let (capture, report, interrupted) = (
            self.capture.clone(),
            self.report.clone(),
            self.interrupted.clone(),
        );
        let beat = self.beat.clone();
        let _task = cx.defer_while_shown(move |ui| {
            // The window closes next and paints no more frames.
            if let Some(beat) = &beat {
                beat.finish();
            }
            if !interrupted.get() {
                *capture.borrow_mut() = Some(ui.capture_workspace());
                *report.borrow_mut() = Some(ui.workspace_report().clone());
            }
            let _close = ui.request_close(&ui.primary_window())?;
            Ok(())
        })?;
        Ok(())
    }
    fn visibility_changed(&mut self, visible: bool) {
        if !visible {
            eprintln!("{INTERRUPTED} the window was hidden during the check");
            self.interrupted.set(true);
        }
    }
}

fn error(message: impl Into<String>) -> io::Error {
    io::Error::other(message.into())
}

/// Changes settings, tab selections and split preferences from gallery defaults.
fn sample(ui: &Runtime) -> Result<Workspace, WorkspaceError> {
    let initial = ui.capture_workspace()?;
    let entries = initial
        .entries()
        .map(|(path, state)| {
            let segments: Vec<_> = path.segments().collect();
            let state = if segments.last() == Some(&"gallery-tabs") {
                state
                    .clone()
                    .with("selected", WorkspaceValue::text("controls-forms")?)?
            } else if segments.last() == Some(&"category-pages")
                && segments.contains(&"controls-forms")
            {
                state
                    .clone()
                    .with("selected", WorkspaceValue::text("forms")?)?
            } else if state.kind() == "split" {
                // A split keeps its extent in single precision, so the sample
                // uses a ratio that survives that exactly and restores equal.
                ViewState::new("split")?
                    .with("rule", WorkspaceValue::text("ratio")?)?
                    .with("extent", WorkspaceValue::number(0.625)?)?
            } else {
                state.clone()
            };
            Ok((path.clone(), state))
        })
        .collect::<Result<Vec<_>, WorkspaceError>>()?;
    Workspace::new(
        WorkspaceSettings::default()
            .with_theme_mode(Some(ThemeMode::Light))
            .with_density(Some(Density::Compact))
            .with_zoom(Some(UiZoom::new(1.25)?)),
        entries,
    )
}

/// Describes how `actual` differs from `expected`: the paths missing from
/// `actual`, the extra ones, the ones whose state changed, and the settings.
/// `None` when the documents are equal.
fn difference(expected: &Workspace, actual: &Workspace) -> Option<String> {
    if expected == actual {
        return None;
    }
    let index = |workspace: &Workspace| -> BTreeMap<String, ViewState> {
        workspace
            .entries()
            .map(|(path, state)| (path.to_string(), state.clone()))
            .collect()
    };
    let (expected_entries, actual_entries) = (index(expected), index(actual));
    let mut parts = Vec::new();
    let missing: Vec<_> = expected_entries
        .keys()
        .filter(|path| !actual_entries.contains_key(*path))
        .collect();
    if !missing.is_empty() {
        parts.push(format!("missing {missing:?}"));
    }
    let extra: Vec<_> = actual_entries
        .keys()
        .filter(|path| !expected_entries.contains_key(*path))
        .collect();
    if !extra.is_empty() {
        parts.push(format!("extra {extra:?}"));
    }
    let changed: Vec<_> = expected_entries
        .iter()
        .filter_map(|(path, state)| {
            let found = actual_entries.get(path)?;
            (found != state).then(|| format!("{path}: {found:?} instead of {state:?}"))
        })
        .collect();
    if !changed.is_empty() {
        parts.push(format!("changed [{}]", changed.join("; ")));
    }
    if expected.settings() != actual.settings() {
        parts.push(format!(
            "settings {:?} instead of {:?}",
            actual.settings(),
            expected.settings()
        ));
    }
    Some(parts.join(", "))
}

pub(crate) fn run(save: bool, path: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let expected = if save {
        None
    } else {
        Some(crate::workspace::decode(&std::fs::read_to_string(path)?)?)
    };
    let restore = expected.as_ref().map(|(workspace, _)| workspace.clone());
    let capture = Capture::default();
    let report = Rc::new(RefCell::new(None));
    let painted = Rc::new(Cell::new(false));
    let interrupted = Rc::new(Cell::new(false));
    let (watchdog, beat) = crate::checks::watchdog::for_probe(INTERRUPTED, STALL_BOUND)?;
    let probe = Finish {
        capture: capture.clone(),
        report: report.clone(),
        painted: painted.clone(),
        beat: Some(beat),
        interrupted: interrupted.clone(),
        until: None,
        notifier: None,
    };
    let gallery = crate::gallery::Gallery::new()?;
    let producer = gallery.producer();
    let result = App::new("pert-ui — Workspace restart check", move |ui| {
        gallery.mount(ui)?;
        let workspace = restore
            .map_or_else(|| sample(ui), Ok)
            .map_err(ApplicationError::new)?;
        let _report = ui
            .restore_workspace(&workspace)
            .map_err(ApplicationError::new)?;
        let _finish = ui.mount_tree(Element::new("restart-check", probe))?;
        Ok(())
    })
    .fonts(crate::noto_fonts())
    .on_error(|_, _, _| ErrorAction::Exit)
    .run();
    watchdog.stop();
    let joined = producer.join();
    result?;
    joined?;
    if interrupted.get() {
        return Err(error("native restart check window was hidden during the check").into());
    }
    if !painted.get() {
        return Err(error("native check never reached painting").into());
    }
    let actual = capture
        .borrow_mut()
        .take()
        .ok_or_else(|| error("check closed before capture"))??;
    let report = report
        .borrow_mut()
        .take()
        .ok_or_else(|| error("missing restore report"))?;
    if !report.is_complete() {
        return Err(error(format!("incomplete restore: {report:?}")).into());
    }
    if let Some((expected, migrated)) = expected {
        // A restored legacy file has no entries for newly introduced pages.
        let actual = if migrated {
            let paths: std::collections::BTreeSet<_> = expected.entries().map(|(p, _)| p).collect();
            Workspace::new(
                *actual.settings(),
                actual
                    .entries()
                    .filter(|(p, _)| paths.contains(p))
                    .map(|(p, state)| (p.clone(), state.clone())),
            )?
        } else {
            actual
        };
        if let Some(difference) = difference(&expected, &actual) {
            return Err(error(format!("restored capture differs: {difference}")).into());
        }
        writeln!(
            io::stdout().lock(),
            "Native restart: restored document matches the saved capture; all entries applied."
        )?;
    } else {
        // The check never overwrites an existing user file.
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)?;
        file.write_all(actual.encode().as_bytes())?;
        file.sync_all()?;
        writeln!(
            io::stdout().lock(),
            "Native restart: saved {} after presentation.",
            path.display()
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
