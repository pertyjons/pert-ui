use super::*;

#[test]
fn hiding_the_window_reports_interruption_before_any_more_steps() {
    let progress = Rc::new(RefCell::new(Progress {
        steps: Vec::new(),
        next: 0,
        acted: None,
        scene: None,
        passed: Vec::new(),
        failure: None,
        suspect: None,
    }));
    let id = Rc::new(RefCell::new(None));
    let probe = Probe {
        progress: progress.clone(),
        painted: Rc::new(Cell::new(0)),
        beat: None,
        id: id.clone(),
        notifier: Rc::new(RefCell::new(None)),
        started: false,
        waiting_until: None,
    };
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(320.0, 240.0, 1.0).unwrap())
        .unwrap();
    *id.borrow_mut() = Some(ui.mount_tree(Element::new(PROBE, probe)).unwrap());
    ui.flush(Duration::ZERO).unwrap();
    assert!(ui.next_deadline().is_some());
    ui.set_window_visible(false).unwrap();
    assert!(ui.next_deadline().is_none());
    ui.set_window_visible(true).unwrap();
    ui.flush(Duration::ZERO).unwrap();
    assert_eq!(
        progress.borrow().failure.as_deref(),
        Some("the interaction window was hidden during the check")
    );
}

#[test]
fn a_failed_step_counts_only_once_the_window_painted_on() {
    let none = Duration::ZERO;
    // Still waiting: too few frames, and the deadline has not passed.
    assert_eq!(settle_suspect("step: wrong", 0, none), None);
    assert_eq!(
        settle_suspect("step: wrong", CONFIRMING_FRAMES - 1, none),
        None
    );
    // The window painted on: the step itself failed.
    assert_eq!(
        settle_suspect("step: wrong", CONFIRMING_FRAMES, FRAME_DEADLINE).as_deref(),
        Some("step: wrong")
    );
    // No frames within the deadline: an interruption that names the step.
    let interrupted = settle_suspect("step: wrong", 1, FRAME_DEADLINE).unwrap();
    assert!(interrupted.starts_with(&crate::checks::watchdog::cause(FRAME_DEADLINE)));
    assert!(interrupted.ends_with("step: wrong"));
}
