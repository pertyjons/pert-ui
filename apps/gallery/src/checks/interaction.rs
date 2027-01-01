//! Native gallery interactions: named targets on gallery pages driven with
//! injected input, each followed by a page-specific assertion.
//!
//! The scenario is a fixed list of steps. Each step acts (injects input) and
//! then checks what the page shows. The native run (`--interaction-check`)
//! opens the real gallery window through `App`, runs each step's action from a
//! deferred task, waits until a frame has been painted after it and at least
//! one step interval has passed (so debounces and other deadlines elapse in
//! real time), and then runs the step's check. The headless run used by the
//! tests performs the same steps on a `Runtime` without a window, advancing
//! time by the same interval.
//!
//! Input enters at the runtime's native entry points the `App` itself calls:
//! `Runtime::command_key_input` for keys (so command bindings and shortcuts
//! route as on the desktop), `Runtime::pointer_input` for the pointer and
//! `Runtime::text_input` for committed text. The window system's events and
//! the adapter's translation of them are not exercised here; the drag smoke
//! and the input probe cover that path. The run is evidence for exactly the
//! steps in [`steps()`], on the platform where it ran.
//!
//! A window the platform reports hidden interrupts the native run with that
//! cause. Not every platform reports it: a window minimized on Wayland can
//! stay visible as far as the probe can tell. The run is then interrupted by
//! the frames that stop arriving: a step whose action is followed by no
//! painted frame within `FRAME_DEADLINE` reports an interruption, and so
//! does the [`watchdog`](crate::checks::watchdog) when the probe itself is no longer
//! served. A minimize also takes the window's focus, which can fail the step
//! in progress before any deadline passes, so a failed step is held until
//! `CONFIRMING_FRAMES` more frames are painted: a window that paints them
//! failed the step, and one that paints none within `FRAME_DEADLINE` was
//! interrupted. Keep the window on screen and focused for the whole run; a
//! window that loses focus and keeps painting reports a failed step.
mod drive;
mod probe;
mod steps;
use drive::ensure;
#[cfg(test)]
use drive::failed;
pub(crate) use drive::page;
use pert_ui::prelude::*;
#[cfg(test)]
use pert_ui::{PresentationAction, Viewport, host::HostIntegration, windowing::PresentationStatus};
pub(crate) use probe::run;
use std::time::Duration;
pub(crate) use steps::steps;

/// Time between an action and its check, and between steps. Longer than the
/// gallery's search debounces, so a debounced query has arrived by the check.
const STEP: Duration = Duration::from_millis(400);

/// A step's action or check; the message of a failure names what was expected
/// and what was found.
type Outcome = Result<(), String>;

/// The gallery's root and the values one step's action leaves for its check.
pub(crate) struct Scene {
    root: WidgetId,
    /// The knob's parameter base before the knob drag.
    knob_before: f32,
    document_scroll: f64,
    /// The floating Search panel's origin before its header drag, then its
    /// size before its grip drag.
    frame_before: Option<(f32, f32)>,
    /// The category and page shown before the run navigates, where Back
    /// returns.
    start: Option<(String, String)>,
}
impl Scene {
    fn new(root: WidgetId) -> Self {
        Self {
            root,
            knob_before: 0.0,
            document_scroll: 0.,
            frame_before: None,
            start: None,
        }
    }
}

/// One interaction: the input it injects and what it then requires.
pub(crate) struct Step {
    /// What the step drives, as recorded in the coverage list.
    pub(crate) name: &'static str,
    act: fn(&mut Runtime, &mut Scene) -> Outcome,
    check: fn(&mut Runtime, &mut Scene) -> Outcome,
}

/// Fails on any validation issue the runtime reports.
fn validated(ui: &Runtime, step: &str) -> Outcome {
    let issues = &ui.validation_report().issues;
    ensure(issues.is_empty(), || {
        format!("{step}: validation issues {issues:?}")
    })
}

/// Serves the presentation requests a headless run has no native host for,
/// as the `App` would: detaching into a new window and closing one.
#[cfg(test)]
fn serve_presentation(ui: &mut Runtime) -> Outcome {
    let primary = ui.primary_window();
    for request in ui.take_presentation_requests().map_err(failed)? {
        let status = match request.action() {
            PresentationAction::Detach { view, options } => {
                let prepared = ui.prepare_detach(view, options.clone()).map_err(failed)?;
                PresentationStatus::Presented(ui.commit_detach(prepared).map_err(failed)?)
            }
            PresentationAction::Close(window) if *window != primary => {
                ui.select_window(window).map_err(failed)?;
                ui.close_detached_window().map_err(failed)?
            }
            _ => continue,
        };
        request.complete(status).map_err(failed)?;
    }
    ui.select_window(&primary).map_err(failed)
}

/// Runs the steps without a window, advancing time by [`STEP`] between each
/// action and its check. Returns the steps that passed.
#[cfg(test)]
pub(crate) fn run_headless() -> Result<Vec<&'static str>, String> {
    let mut ui = crate::noto_runtime();
    let root = crate::gallery::Gallery::new()
        .map_err(failed)?
        .mount(&mut ui)
        .map_err(failed)?;
    ui.set_viewport(Viewport::new(960.0, 640.0, 1.0).map_err(failed)?)
        .map_err(failed)?;
    ui.flush(ui.now()).map_err(failed)?;
    let mut scene = Scene::new(root);
    let mut passed = Vec::new();
    for step in steps() {
        (step.act)(&mut ui, &mut scene).map_err(|error| format!("{}: {error}", step.name))?;
        ui.flush(ui.now())
            .map_err(|error| format!("{}: {error}", step.name))?;
        serve_presentation(&mut ui).map_err(|error| format!("{}: {error}", step.name))?;
        let later = ui.now() + STEP;
        ui.flush(later)
            .map_err(|error| format!("{}: {error}", step.name))?;
        (step.check)(&mut ui, &mut scene).map_err(|error| format!("{}: {error}", step.name))?;
        validated(&ui, step.name)?;
        passed.push(step.name);
    }
    Ok(passed)
}
