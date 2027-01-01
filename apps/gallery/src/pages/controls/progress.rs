//! Progress bars, spinners and an application timer.
use crate::gallery::{intro, label, page, section};
use pert_ui::component::*;
use pert_ui::prelude::*;
use pert_ui::{IntervalTimer, MotionPreference};
use std::{cell::RefCell, rc::Rc};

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
                "Running, extent unknown. Still under reduced motion \
                 (Settings › Motion › Full to animate)."
                    .to_owned()
            }
            ProgressStatus::Indeterminate => "Running, extent unknown. Animating.".to_owned(),
            ProgressStatus::Determinate(_) if reduced => format!(
                "Step {done} of {STEPS}. Still under reduced motion \
                 (Settings › Motion › Full to animate)."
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
            [Element::new(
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
                            "A full track in the Error role, for a fraction nobody knows. \
                             The reason is the application's to present.",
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
            )],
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
