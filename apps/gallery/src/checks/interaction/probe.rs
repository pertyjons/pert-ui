//! The native run: a probe beside the gallery that performs the steps between
//! painted frames.
use super::drive::{ensure, failed};
use super::{STEP, Scene, Step, steps, validated};
use pert_ui::component::*;
use pert_ui::host::HostIntegration;
use pert_ui::prelude::*;
use std::{
    cell::{Cell, RefCell},
    io::{self, Write},
    rc::Rc,
    time::{Duration, Instant},
};

/// How long a check may wait for a frame painted after its action.
const FRAME_DEADLINE: Duration = Duration::from_secs(5);
/// How long the watchdog lets the probe go without painting a frame once it
/// has painted one. Longer than [`FRAME_DEADLINE`], so a step that can still
/// report the missing frame itself does so first.
const STALL_BOUND: Duration = Duration::from_secs(10);
/// What the probe prints before the cause of an interruption;
/// `pert-ui-native-checks` matches it.
const INTERRUPTED: &str = "Interaction interrupted:";
/// Key of the probe root the native run mounts beside the gallery.
const PROBE: &str = "interaction-check";

/// Frames a window must paint after a failed step for the failure to count
/// as the step's own. More than one, since a frame already on its way can
/// still arrive after the window is hidden.
const CONFIRMING_FRAMES: u64 = 2;

/// Why a step did not pass.
enum Fault {
    /// The step's action or check failed.
    Step(String),
    /// No frame followed the step's action in time; already reported.
    Interrupted(String),
}

/// Where the native run is: the next step to act or check.
struct Progress {
    steps: Vec<Step>,
    next: usize,
    /// Set after the step `next` acted: the paint count then and when.
    acted: Option<(u64, Instant)>,
    scene: Option<Scene>,
    passed: Vec<&'static str>,
    failure: Option<String>,
    /// A failed step waiting for frames to confirm it: its message, the
    /// paint count then and when.
    suspect: Option<(String, u64, Instant)>,
}

impl Progress {
    fn new(steps: Vec<Step>) -> Self {
        Self {
            steps,
            next: 0,
            acted: None,
            scene: None,
            passed: Vec::new(),
            failure: None,
            suspect: None,
        }
    }
    /// Whether the run has passed or failed.
    fn finished(&self) -> bool {
        self.failure.is_some() || self.next >= self.steps.len()
    }
}

/// Decides a held step failure: `Some` with the run's failure once frames
/// confirmed it or their absence interrupted the run, `None` while waiting.
fn settle_suspect(message: &str, frames: u64, waited: Duration) -> Option<String> {
    if frames >= CONFIRMING_FRAMES {
        return Some(message.to_owned());
    }
    (waited >= FRAME_DEADLINE).then(|| {
        let cause = crate::checks::watchdog::cause(FRAME_DEADLINE);
        eprintln!("{INTERRUPTED} {cause}; the step in progress had failed: {message}");
        format!("{cause}; the step in progress had failed: {message}")
    })
}

/// The native run's probe: a root beside the gallery whose update deadline paces the
/// steps and whose paints prove a frame after each action.
struct Probe {
    progress: Rc<RefCell<Progress>>,
    painted: Rc<Cell<u64>>,
    /// Tells the stall watchdog of each painted frame; absent without one.
    beat: Option<crate::checks::watchdog::Beat>,
    id: Rc<RefCell<Option<WidgetId>>>,
    /// The notifier requests event-phase delivery when an update deadline arrives.
    notifier: Option<Notifier>,
    /// Whether the first tick has been armed; it waits for the first presentation.
    started: bool,
    waiting_until: Option<Duration>,
}
impl Component for Probe {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let notifier = self.notifier.get_or_insert_with(|| cx.notifier());
        if self.progress.borrow().failure.is_some() {
            notifier.request();
            return Ok(());
        }
        let now = cx.now();
        let Some(until) = self.waiting_until else {
            let delay = if self.started {
                STEP
            } else {
                Duration::from_secs(1)
            };
            self.started = true;
            self.waiting_until = Some(now.checked_add(delay).ok_or(RuntimeError::Exhausted)?);
            return cx.wake_after(delay);
        };
        if now < until {
            return cx.wake_after(until - now);
        }
        self.waiting_until = None;
        notifier.request();
        Ok(())
    }
    fn paint(&self, _: &mut Painter) -> Result<(), DrawError> {
        self.painted.set(self.painted.get() + 1);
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
        let (progress, painted, id) =
            (self.progress.clone(), self.painted.clone(), self.id.clone());
        let beat = self.beat.clone();
        let _task = cx.defer_while_shown(move |ui| {
            advance(ui, &progress, &painted, &id)?;
            if let Some(beat) = &beat
                && progress.borrow().finished()
            {
                // The window closes next and paints no more frames.
                beat.finish();
            }
            Ok(())
        })?;
        Ok(())
    }
    fn visibility_changed(&mut self, visible: bool) {
        if !visible {
            let reason = "the interaction window was hidden during the check";
            eprintln!("{INTERRUPTED} {reason}");
            self.progress.borrow_mut().failure = Some(reason.into());
        }
    }
}

/// Acts or checks the next step, then asks the probe to arm its next wake, or
/// closes the window when the run passed or failed.
fn advance(
    ui: &mut Runtime,
    progress: &RefCell<Progress>,
    painted: &Cell<u64>,
    id: &RefCell<Option<WidgetId>>,
) -> Result<(), RuntimeError> {
    let probe = id.borrow().clone().ok_or(RuntimeError::Unmounted)?;
    let finished = {
        let mut state = progress.borrow_mut();
        let state = &mut *state;
        if state.failure.is_some() {
            // Already decided, for example by a window reported hidden.
        } else if let Some((message, mark, at)) = &state.suspect {
            let frames = painted.get().saturating_sub(*mark);
            state.failure = settle_suspect(message, frames, at.elapsed());
        } else if state.next < state.steps.len() {
            match step_once(ui, state, painted, &probe) {
                Ok(()) => {}
                Err(Fault::Interrupted(message)) => state.failure = Some(message),
                Err(Fault::Step(message)) => {
                    state.suspect = Some((message, painted.get(), Instant::now()));
                }
            }
        }
        state.finished()
    };
    if finished {
        let _close = ui.request_close(&ui.primary_window())?;
        return Ok(());
    }
    ui.invalidate(&probe, Invalidation::Paint)
}

fn step_once(
    ui: &mut Runtime,
    state: &mut Progress,
    painted: &Cell<u64>,
    probe: &WidgetId,
) -> Result<(), Fault> {
    let Some(scene) = state.scene.as_mut() else {
        return Err(Fault::Step("the gallery root is missing".into()));
    };
    let step = &state.steps[state.next];
    match state.acted {
        None => {
            (step.act)(ui, scene)
                .map_err(|error| Fault::Step(format!("{}: {error}", step.name)))?;
            ui.invalidate(probe, Invalidation::Paint)
                .map_err(|error| Fault::Step(failed(error)))?;
            state.acted = Some((painted.get(), Instant::now()));
        }
        Some((mark, at)) => {
            if painted.get() <= mark {
                // The window stopped presenting without the platform
                // reporting it hidden: an interruption, not a failed step.
                return ensure(at.elapsed() < FRAME_DEADLINE, || {
                    let cause = crate::checks::watchdog::cause(FRAME_DEADLINE);
                    eprintln!("{INTERRUPTED} {cause}");
                    format!("{}: {cause}", step.name)
                })
                .map_err(Fault::Interrupted);
            }
            (step.check)(ui, scene)
                .map_err(|error| Fault::Step(format!("{}: {error}", step.name)))?;
            validated(ui, step.name).map_err(Fault::Step)?;
            state.passed.push(step.name);
            state.acted = None;
            state.next += 1;
        }
    }
    Ok(())
}

/// Opens the gallery in a native window and runs every step against it; `software` presents CPU frames instead
/// of using the GPU.
pub(crate) fn run(software: bool) -> Result<(), Box<dyn std::error::Error>> {
    let progress = Rc::new(RefCell::new(Progress::new(steps())));
    let painted = Rc::new(Cell::new(0));
    let id = Rc::new(RefCell::new(None));
    let (watchdog, beat) = crate::checks::watchdog::for_probe(INTERRUPTED, STALL_BOUND)?;
    let probe = Probe {
        progress: progress.clone(),
        painted: painted.clone(),
        beat: Some(beat),
        id: id.clone(),
        notifier: None,
        started: false,
        waiting_until: None,
    };
    let gallery = crate::gallery::Gallery::new()?;
    let producer = gallery.producer();
    let scene = progress.clone();
    let app = App::new("pert-ui — Gallery interaction check", move |ui| {
        let root = gallery.mount(ui)?;
        scene.borrow_mut().scene = Some(Scene::new(root));
        let probe = ui.mount_tree(Element::new(PROBE, probe))?;
        *id.borrow_mut() = Some(probe);
        Ok(())
    })
    .fonts(crate::noto_fonts())
    .on_error(|_, _, _| ErrorAction::Exit);
    let app = if software {
        app.software_rendering()
    } else {
        app
    };
    let result = app.run();
    watchdog.stop();
    let joined = producer.join();
    result?;
    joined?;
    let state = progress.borrow();
    let mut out = io::stdout().lock();
    for name in &state.passed {
        writeln!(out, "Interaction passed: {name}")?;
    }
    if let Some(failure) = &state.failure {
        return Err(io::Error::other(format!("interaction check failed: {failure}")).into());
    }
    if state.next < state.steps.len() {
        return Err(io::Error::other(format!(
            "the window closed after {} of {} steps",
            state.next,
            state.steps.len()
        ))
        .into());
    }
    writeln!(
        out,
        "Native interactions: {} steps passed on the real gallery window; input entered at the runtime's native entry points.",
        state.passed.len()
    )?;
    Ok(())
}

#[cfg(test)]
mod tests;
