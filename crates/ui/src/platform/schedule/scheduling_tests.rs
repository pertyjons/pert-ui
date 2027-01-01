use super::*;
use crate::{Component, Runtime, UpdateContext};
use std::{cell::Cell, rc::Rc};

/// The structure `Runner::recover_device` uses: one device allowance for
/// the application, one surface budget per window, and every window's
/// budget restored on the recreated device.
#[test]
fn acquisition_failures_then_loss_notice_get_one_device_recovery_and_fresh_window_budgets()
-> Result<(), AppError> {
    let root = crate::noto_runtime().primary_window();
    let mut device = DeviceRecovery::default();
    let mut exhausted = NativeState::new(root.clone());
    let mut other = NativeState::new(root);
    // Unclassified acquisition failures give the queued loss notice time
    // to arrive; one window used its whole budget before it did.
    for delay in [16, 32, 48] {
        assert_eq!(
            exhausted.recovery.retry_delay()?,
            Duration::from_millis(delay)
        );
    }
    assert_eq!(other.recovery.retry_delay()?, Duration::from_millis(16));
    exhausted.surface_blocked = true;
    device.device_lost("device disappeared during acquisition".into())?;
    for window in [&mut exhausted, &mut other] {
        window.device_recreated();
        assert!(window.dirty && !window.surface_blocked && window.retry_at.is_none());
        for delay in [16, 32, 48] {
            assert_eq!(window.recovery.retry_delay()?, Duration::from_millis(delay));
        }
        assert!(matches!(
            window.recovery.retry_delay(),
            Err(AppError::Surface(_))
        ));
        window.recovery.presented();
        assert_eq!(window.recovery.retry_delay()?, Duration::from_millis(16));
    }
    assert!(matches!(
        device.device_lost("lost again".into()),
        Err(AppError::DeviceLost(_))
    ));
    Ok(())
}

/// Every hide path records the focused widget before the runtime clears
/// focus, so the widget is focused again when the window shows.
#[test]
fn hiding_then_showing_a_window_restores_its_focused_widget() -> Result<(), AppError> {
    let mut runtime = crate::noto_runtime();
    runtime.set_viewport(crate::Viewport::new(320.0, 100.0, 1.0)?)?;
    let text = runtime.signal(String::new());
    let field = runtime.mount_tree(crate::Element::new("field", crate::TextField::new(text)))?;
    runtime.flush(Duration::ZERO)?;
    runtime.focus(&field)?;
    let mut state = NativeState::new(runtime.primary_window());
    state.apply_visibility(&mut runtime, false)?;
    assert_eq!(runtime.focused(), None);
    assert_eq!(state.restore_focus.as_ref(), Some(&field));
    // A repeated hide (occlusion after a minimize) keeps the target.
    state.apply_visibility(&mut runtime, false)?;
    assert_eq!(state.restore_focus.as_ref(), Some(&field));
    state.apply_visibility(&mut runtime, true)?;
    runtime.flush(Duration::from_millis(1))?;
    state.return_focus(&mut runtime)?;
    assert_eq!(runtime.focused(), Some(field));
    Ok(())
}

/// A dialog suspended by a hide gets focus back only with the window's own:
/// a resize or a redraw can show a window that is not the active one.
#[test]
fn showing_an_inactive_window_leaves_its_dialog_without_focus() -> Result<(), AppError> {
    use crate::{Dialog, DialogController, DialogStatus, Element, TextField};
    for active in [false, true] {
        let mut runtime = crate::noto_runtime();
        runtime.set_viewport(crate::Viewport::new(400.0, 300.0, 1.0)?)?;
        let controller = DialogController::new(&runtime);
        let field = |key| Element::new(key, TextField::new(runtime.signal(String::new())));
        let (anchor, content) = (field("anchor"), field("name"));
        let root = runtime.mount_tree(Element::new(
            "root",
            Dialog::new(controller.clone(), anchor, content),
        ))?;
        runtime.flush(Duration::ZERO)?;
        controller.open()?;
        runtime.flush(Duration::ZERO)?;
        let name = runtime.find(&root, &["dialog", "name"])?;
        assert!(name.is_some());
        assert_eq!(runtime.focused(), name);
        let mut state = NativeState::new(runtime.primary_window());
        state.window_focused(&mut runtime, true, false)?;
        state.apply_visibility(&mut runtime, false)?;
        state.window_focused = active;
        state.apply_visibility(&mut runtime, true)?;
        runtime.flush(Duration::from_millis(1))?;
        assert_eq!(controller.status().get()?, DialogStatus::Open);
        assert_eq!(runtime.focused(), name.clone().filter(|_| active));
        state.window_focused = true;
        state.return_focus(&mut runtime)?;
        assert_eq!(runtime.focused(), name);
    }
    Ok(())
}

/// Hiding a hidden window again, or showing it without focus, leaves a key
/// held in the active window alone.
#[test]
fn a_hidden_windows_changes_keep_a_held_key_in_the_active_window() -> Result<(), AppError> {
    use crate::{Column, Element, Label, View};
    let mut runtime = crate::noto_runtime();
    let panel = View::new(Element::new("away", Label::new("Away")));
    let root = runtime.mount_tree(Element::new(
        "root",
        Column::new([Element::new("panel", panel)]),
    ))?;
    let panel = runtime.find(&root, &["panel"])?;
    let panel = panel.ok_or(RuntimeError::Unmounted)?;
    let main = runtime.primary_window();
    let prepared = runtime.prepare_detach(&panel, crate::NativeWindowOptions::new("Panel")?)?;
    let detached = runtime.commit_detach(prepared)?;
    let mut state = NativeState::new(detached.clone());
    state.apply_visibility(&mut runtime, false)?;
    runtime.select_window(&main)?;
    runtime.key_input(crate::KeyCode::ShiftLeft, crate::KeyAction::Press)?;
    runtime.select_window(&detached)?;
    for visible in [false, true] {
        state.apply_visibility(&mut runtime, visible)?;
        assert!(runtime.keyboard().modifiers().shift, "visible: {visible}");
    }
    Ok(())
}

/// The flush before a restore can focus a resumed dialog's first field
/// itself; the restore does not step past it to the next one.
#[test]
fn a_resumed_dialog_whose_field_was_disabled_focuses_its_first_field() -> Result<(), AppError> {
    use crate::{Button, Column, Dialog, DialogController, Element};
    let mut runtime = crate::noto_runtime();
    runtime.set_viewport(crate::Viewport::new(400.0, 300.0, 1.0)?)?;
    let controller = DialogController::new(&runtime);
    let enabled = runtime.signal(true);
    let button = |key| Element::new(key, Button::new(key, |_| Ok(())));
    let third = Button::new("three", |_| Ok(())).enabled(enabled.read_only());
    let content = Column::new([button("one"), button("two"), Element::new("three", third)]);
    let root = runtime.mount_tree(Element::new(
        "root",
        Dialog::new(
            controller.clone(),
            button("anchor"),
            Element::new("form", content),
        ),
    ))?;
    runtime.flush(Duration::ZERO)?;
    controller.open()?;
    runtime.flush(Duration::ZERO)?;
    let find = |runtime: &Runtime, key| runtime.find(&root, &["dialog", "form", key]);
    let one = find(&runtime, "one")?;
    let three = find(&runtime, "three")?.ok_or(RuntimeError::Unmounted)?;
    runtime.focus(&three)?;
    let mut state = NativeState::new(runtime.primary_window());
    state.window_focused = true;
    state.apply_visibility(&mut runtime, false)?;
    enabled.set(false)?;
    state.apply_visibility(&mut runtime, true)?;
    state.return_focus(&mut runtime)?;
    assert!(one.is_some());
    assert_eq!(runtime.focused(), one);
    Ok(())
}

struct Timed(Rc<Cell<u32>>);
impl Component for Timed {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn timer_elapsed(&mut self, _: &mut crate::EventContext) -> Result<(), RuntimeError> {
        self.0.set(self.0.get() + 1);
        Ok(())
    }
}
/// A runtime whose focused widget armed a one-second timer while its
/// window was being created, as application setup can, and the count of
/// the timer's deliveries.
fn timed_widget() -> Result<(Runtime, crate::WidgetId, Rc<Cell<u32>>), AppError> {
    let mut runtime = crate::noto_runtime();
    runtime.set_viewport(crate::Viewport::new(320.0, 100.0, 1.0)?)?;
    let fired = Rc::new(Cell::new(0));
    let timed = runtime.mount_tree(crate::Element::new("timed", Timed(fired.clone())))?;
    runtime.flush(Duration::ZERO)?;
    runtime.event(&timed, |cx| cx.set_timer(Duration::from_secs(1)))??;
    assert_eq!(runtime.focused(), Some(timed.clone()));
    Ok((runtime, timed, fired))
}

/// macOS reports a new window's surface occluded until the window server
/// first shows it. That pauses presentation without hiding the window, so
/// focus and the timer armed during setup survive; once the window has
/// been on screen, the same block is a hide that ends both.
#[test]
fn a_blocked_surface_hides_a_window_only_after_it_has_been_on_screen() -> Result<(), AppError> {
    let (mut runtime, timed, fired) = timed_widget()?;
    let mut state = NativeState::new(runtime.primary_window());
    state.size = PhysicalSize::new(320, 100);
    state.surface_blocked = true;
    assert!(state.presentation_blocked());
    assert!(!state.content_hidden());
    state.apply_visibility(&mut runtime, !state.content_hidden())?;
    assert_eq!(runtime.focused(), Some(timed.clone()));
    runtime.flush(Duration::from_secs(1))?;
    assert_eq!(fired.get(), 1, "the setup timer fired");

    runtime.event(&timed, |cx| cx.set_timer(Duration::from_secs(1)))??;
    state.exposed = true;
    assert!(state.content_hidden());
    state.apply_visibility(&mut runtime, !state.content_hidden())?;
    assert_eq!(runtime.focused(), None);
    assert_eq!(state.restore_focus.as_ref(), Some(&timed));
    state.surface_blocked = false;
    state.apply_visibility(&mut runtime, !state.content_hidden())?;
    runtime.flush(Duration::from_secs(3))?;
    assert_eq!(fired.get(), 1, "hiding cancelled the timer");
    Ok(())
}

/// Occlusion the window system reports hides a window whether or not it
/// has been on screen yet; only a blocked surface depends on that.
#[test]
fn reported_occlusion_hides_a_window_before_it_has_been_on_screen() {
    let mut state = NativeState::new(crate::noto_runtime().primary_window());
    state.size = PhysicalSize::new(320, 100);
    assert!(!state.content_hidden());
    state.occluded = true;
    assert!(state.content_hidden());
    state.occluded = false;
    state.size = PhysicalSize::new(0, 100);
    assert!(state.content_hidden());
}

/// winit's macOS backend announces a new window's initial focus state as
/// a loss before the window becomes key. Without an earlier gain that is
/// no loss: the widget the application focused keeps focus and its timer.
/// A loss after a gain releases focus and cancels the timer.
#[test]
fn a_focus_loss_before_the_first_gain_keeps_focus_and_timers() -> Result<(), AppError> {
    let (mut runtime, timed, fired) = timed_widget()?;
    let mut state = NativeState::new(runtime.primary_window());
    assert!(!state.window_focused(&mut runtime, false, false)?);
    assert_eq!(runtime.focused(), Some(timed.clone()));
    runtime.flush(Duration::from_secs(1))?;
    assert_eq!(fired.get(), 1, "the setup timer fired");

    runtime.event(&timed, |cx| cx.set_timer(Duration::from_secs(1)))??;
    // The gain as the window's focus event records it; applying it here
    // would need a presentable window.
    state.window_focused = true;
    assert!(state.window_focused(&mut runtime, false, false)?);
    assert!(!state.window_focused);
    assert_eq!(runtime.focused(), None);
    assert_eq!(state.restore_focus.as_ref(), Some(&timed));
    runtime.flush(Duration::from_secs(3))?;
    assert_eq!(fired.get(), 1, "the loss cancelled the timer");
    Ok(())
}

/// On macOS the first redraw can find the surface blocked before the
/// window reports its first focus gain. That gain must not clear the
/// focus and cancel the timer the application set up: the test state has
/// no surface, so it cannot present, as during that blocked startup.
#[test]
fn a_focus_gain_before_the_window_can_present_keeps_focus_and_timers() -> Result<(), AppError> {
    let (mut runtime, timed, fired) = timed_widget()?;
    let mut state = NativeState::new(runtime.primary_window());
    state.size = PhysicalSize::new(320, 100);
    assert!(!state.window_focused(&mut runtime, false, false)?);
    state.surface_blocked = true;
    state.apply_visibility(&mut runtime, !state.content_hidden())?;
    assert!(!state.presentable());
    assert!(!state.window_focused(&mut runtime, true, false)?);
    assert!(state.window_focused);
    assert_eq!(runtime.focused(), Some(timed.clone()));
    state.surface_blocked = false;
    state.apply_visibility(&mut runtime, !state.content_hidden())?;
    assert_eq!(runtime.focused(), Some(timed));
    runtime.flush(Duration::from_secs(1))?;
    assert_eq!(fired.get(), 1, "the setup timer fired");
    Ok(())
}

/// While the compositor withholds a redraw, an animating window does not
/// flush, except for a capture job that targets it: that job is admitted,
/// flushed for and rendered on the scheduling turn instead of waiting for
/// a redraw that may never come.
#[test]
fn withheld_redraw_flushes_for_a_waiting_capture_only() -> Result<(), AppError> {
    let mut runtime = crate::noto_runtime();
    runtime.set_capture_support(true);
    runtime.set_viewport(crate::Viewport::new(320.0, 100.0, 1.0)?)?;
    runtime.mount_tree(crate::Element::new("live", Live))?;
    let root = runtime.primary_window();
    assert_eq!(prepare_updates(&mut runtime, Duration::ZERO, true)?, 1);
    runtime.paint()?;
    let now = Duration::from_secs(1);
    let ready = updates_ready(&runtime, &root, true);
    assert!(!ready);
    assert_eq!(prepare_updates(&mut runtime, now, ready)?, 0);
    let _reply = runtime.request_capture(crate::CaptureRequest::new(crate::CaptureTarget::window(
        &root,
    )));
    let ready = updates_ready(&runtime, &root, true);
    assert!(ready);
    assert_eq!(prepare_updates(&mut runtime, now, ready)?, 1);
    let jobs = runtime.pending_captures();
    assert_eq!(jobs.len(), 1);
    assert!(runtime.capture_scene(&jobs[0]).is_ok());
    Ok(())
}

/// The state `on_error` changes on every call, and a copy of its count
/// the test reads.
struct Failures {
    calls: u32,
    seen: Rc<Cell<u32>>,
}

/// New-behavior test (P11) 3: `on_error` keeps the state it changes
/// across the runner's recovery path. Named assertion: `seen == 4`, and
/// the fourth failure returns the original error. Mutation checked:
/// `Running::handle_error` writes the default report even when a handler
/// is installed (`seen == 0`).
#[test]
fn component_failures_back_off_and_successful_flush_does_not_reset_paint_budget()
-> Result<(), AppError> {
    let seen = Rc::new(Cell::new(0));
    let failures = Failures {
        calls: 0,
        seen: seen.clone(),
    };
    let app = App::new("recovery", move |_| Ok(failures))
        .fonts(super::noto_fonts())
        .on_error(|ui, failures, _| {
            failures.calls += 1;
            failures.seen.set(failures.calls);
            assert!(ui.keyboard().pressed().next().is_none());
            crate::ErrorAction::Retry
        });
    let mut app = Running::from(app.start()?);
    let mut recovery = ComponentRecovery::default();
    let mut now = Duration::ZERO;
    for milliseconds in [100, 200, 400] {
        let deadline = recovery.handle(
            &mut app,
            AppError::Drawing(crate::DrawError::Scene(crate::SceneError::InvalidColor)),
            now,
        )?;
        assert_eq!(deadline - now, Duration::from_millis(milliseconds));
        assert!(recovery.waiting(now));
        assert!(recovery.waiting(deadline - Duration::from_nanos(1)));
        assert!(!recovery.waiting(deadline));
        app.host.runtime.flush(deadline)?;
        now = deadline;
    }
    assert!(matches!(
        recovery.handle(
            &mut app,
            AppError::Drawing(crate::DrawError::Scene(crate::SceneError::InvalidColor)),
            now
        ),
        Err(AppError::Drawing(crate::DrawError::Scene(
            crate::SceneError::InvalidColor
        )))
    ));
    // The handler's changes to its state persisted from call to call.
    assert_eq!(seen.get(), 4);
    // A presented frame starts a new independent recovery allowance.
    recovery = ComponentRecovery::default();
    assert!(
        recovery
            .handle(
                &mut app,
                AppError::Runtime(RuntimeError::BorrowConflict),
                now
            )
            .is_ok()
    );
    Ok(())
}

/// New-behavior test (P11) 4: one handler, installed before the start,
/// repairs runtime state, then exits with the original error. Named
/// assertions: the repair, the retained error, and the new error on
/// `Exit`. Mutation checked: `ComponentRecovery::handle` returns the
/// retained error instead of the new one on `Exit`.
#[test]
fn custom_error_policy_can_repair_state_or_exit_with_original_error() -> Result<(), AppError> {
    let slot = Rc::new(std::cell::RefCell::new(None));
    let fill = slot.clone();
    let action = Rc::new(Cell::new(crate::ErrorAction::Retry));
    let (repaired, decided) = (slot.clone(), action.clone());
    let app = App::new("repair", move |ui| {
        let signal = ui.signal(0);
        *fill.borrow_mut() = Some(signal.clone());
        Ok(signal)
    })
    .fonts(super::noto_fonts())
    .on_error(move |_, _, error| {
        assert!(matches!(
            error,
            AppError::Runtime(RuntimeError::BorrowConflict | RuntimeError::Exhausted)
        ));
        repaired.borrow().as_ref().unwrap().set(1).unwrap();
        decided.get()
    });
    let mut app = Running::from(app.start()?);
    let repair = slot.borrow().clone().unwrap();
    let mut recovery = ComponentRecovery::default();
    recovery.handle(
        &mut app,
        AppError::Runtime(RuntimeError::BorrowConflict),
        Duration::ZERO,
    )?;
    assert_eq!(repair.get()?, 1);
    assert!(recovery.error.is_some()); // retained if close occurs during backoff
    action.set(crate::ErrorAction::Exit);
    assert!(matches!(
        recovery.handle(
            &mut app,
            AppError::Runtime(RuntimeError::Exhausted),
            Duration::ZERO
        ),
        Err(AppError::Runtime(RuntimeError::Exhausted))
    ));
    Ok(())
}

struct Live;
impl Component for Live {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        cx.animate()?;
        Ok(())
    }
}
#[test]
fn withheld_redraw_suspends_live_updates_until_compositor_resumes() -> Result<(), RuntimeError> {
    let mut runtime = crate::noto_runtime();
    runtime.set_viewport(crate::Viewport::new(320.0, 100.0, 1.0)?)?;
    runtime.mount_tree(crate::Element::new("live", Live))?;
    assert_eq!(prepare_updates(&mut runtime, Duration::ZERO, true)?, 1);
    let pending = runtime.next_deadline();
    assert!(pending.is_some());
    for seconds in 1..=30 {
        assert_eq!(
            prepare_updates(&mut runtime, Duration::from_secs(seconds), false)?,
            0
        );
        assert_eq!(
            presentation_deadline(false, runtime.next_deadline(), None),
            None
        );
        assert_eq!(runtime.next_deadline(), pending);
    }
    // One current update, no catch-up frames for the elapsed hidden interval.
    let now = Duration::from_secs(31);
    assert_eq!(prepare_updates(&mut runtime, now, true)?, 1);
    assert!(runtime.next_deadline().is_some_and(|time| time > now));
    Ok(())
}

/// Invokes a command from a timer, `left` times in a row through the action.
struct Invoker {
    command: Rc<std::cell::RefCell<Option<crate::CommandId>>>,
}
impl Component for Invoker {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn timer_elapsed(&mut self, cx: &mut crate::EventContext) -> Result<(), RuntimeError> {
        if let Some(command) = self.command.borrow().as_ref() {
            let context = cx.command_context(crate::CommandSource::Programmatic);
            let _receipt = cx.invoke_command(command, context)?;
        }
        Ok(())
    }
}

/// A command invoked while a redraw flushes runs in the next flush, which the
/// redraw makes before it paints instead of failing the window; one that never
/// stops being invoked is still reported.
#[test]
fn a_redraw_runs_the_commands_its_flush_queued_before_it_paints() -> Result<(), AppError> {
    let mut runtime = crate::noto_runtime();
    runtime.set_viewport(crate::Viewport::new(100.0, 100.0, 1.0)?)?;
    let command = Rc::new(std::cell::RefCell::new(None));
    let id = runtime.mount_tree(crate::Element::new(
        "invoker",
        Invoker {
            command: command.clone(),
        },
    ))?;
    let (runs, repeat) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let (count, left, again, target) = (runs.clone(), repeat.clone(), command.clone(), id.clone());
    *command.borrow_mut() = Some(runtime.register_command(
        "Count",
        crate::CommandScope::Application,
        Vec::new(),
        move |ui, context| {
            count.set(count.get() + 1);
            if left.get() > 0 {
                left.set(left.get() - 1);
                let command = again.borrow().clone().ok_or(RuntimeError::Unmounted)?;
                let context = context.clone();
                let _receipt = ui.event(&target, |cx| cx.invoke_command(&command, context))??;
            }
            Ok(())
        },
    )?);
    runtime.flush(Duration::ZERO)?;
    let root = runtime.primary_window();
    let mut now = Duration::ZERO;
    for (chained, ran) in [(0, 1), (3, 4)] {
        runs.set(0);
        repeat.set(chained);
        runtime.event(&id, |cx| cx.set_timer(Duration::from_millis(1)))??;
        now += Duration::from_millis(2);
        assert!(settled_scene(&mut runtime, &root, now)?.is_some());
        assert_eq!(runs.get(), ran);
    }
    repeat.set(u32::MAX);
    runtime.event(&id, |cx| cx.set_timer(Duration::from_millis(1)))??;
    now += Duration::from_millis(2);
    assert!(matches!(
        settled_scene(&mut runtime, &root, now),
        Err(AppError::Drawing(crate::DrawError::PendingUpdates))
    ));
    Ok(())
}

/// Reactivation passes focus on from a widget disabled while the window was
/// inactive, and gives it back to one that was focused without being focusable.
#[test]
fn reactivation_skips_a_widget_disabled_meanwhile() -> Result<(), AppError> {
    let mut runtime = crate::noto_runtime();
    runtime.set_viewport(crate::Viewport::new(320.0, 100.0, 1.0)?)?;
    let enabled = runtime.signal(true);
    let root = runtime.mount_tree(crate::Element::new(
        "root",
        crate::Column::new([
            crate::Element::new(
                "first",
                crate::Button::new("First", |_| Ok(())).enabled(enabled.read_only()),
            ),
            crate::Element::new("second", crate::Button::new("Second", |_| Ok(()))),
            crate::Element::new("label", crate::Label::new("Label")),
        ]),
    ))?;
    runtime.flush(Duration::ZERO)?;
    let find = |runtime: &crate::Runtime, key| {
        runtime
            .find(&root, &[key])
            .map(|id| id.ok_or(RuntimeError::Unmounted))
    };
    let (first, second) = (find(&runtime, "first")??, find(&runtime, "second")??);
    let label = find(&runtime, "label")??;
    let mut state = NativeState::new(runtime.primary_window());
    runtime.focus(&first)?;
    state.release_focus(&mut runtime)?;
    // Restoring settles the change first; no flush has seen it yet.
    enabled.set(false)?;
    state.return_focus(&mut runtime)?;
    assert_eq!(runtime.focused(), Some(second));
    runtime.focus(&label)?;
    state.release_focus(&mut runtime)?;
    state.return_focus(&mut runtime)?;
    assert_eq!(runtime.focused(), Some(label));
    Ok(())
}

#[test]
fn presentation_waits_for_the_first_available_deadline_only_when_ready() {
    let early = Some(Duration::from_millis(10));
    let late = Some(Duration::from_millis(50));
    for (runtime, retry) in [(early, late), (late, early), (early, None), (None, early)] {
        assert_eq!(presentation_deadline(true, runtime, retry), early);
        assert_eq!(presentation_deadline(false, runtime, retry), None);
    }
    assert_eq!(presentation_deadline(true, None, None), None);
}
