use super::*;
use crate::platform::presenter::RenderError;

#[test]
fn diagonal_cursors_preserve_the_resize_axis() {
    use winit::window::CursorIcon as Native;
    assert_eq!(
        native_cursor(crate::CursorIcon::ResizeDiagonal),
        Native::NwseResize
    );
    assert_eq!(
        native_cursor(crate::CursorIcon::ResizeAntiDiagonal),
        Native::NeswResize
    );
}

#[test]
fn motion_is_delivered_before_a_modifier_change() {
    assert!(flushes_motion_first(&WindowEvent::ModifiersChanged(
        winit::event::Modifiers::default()
    )));
    assert!(flushes_motion_first(&WindowEvent::Ime(
        winit::event::Ime::Enabled
    )));
    assert!(!flushes_motion_first(&WindowEvent::RedrawRequested));
}

/// `run` returns a closed window's pending error when nothing else
/// failed, and every other source takes precedence over it.
#[test]
fn the_terminal_error_follows_runs_precedence() {
    let message = |error: Option<AppError>| error.map(|error| error.to_string());
    let retired = || Some(AppError::Surface("retired".into()));
    assert_eq!(
        message(terminal_error(None, None, None, [None, None], retired())),
        Some("presentation surface failed: retired".into())
    );
    assert_eq!(
        terminal_error(None, None, None, [None], None).map(|_| ()),
        None
    );
    let sources = |level: usize| {
        let at =
            |index: usize, name: &str| (index >= level).then(|| AppError::Surface(name.to_owned()));
        terminal_error(
            at(0, "event loop"),
            at(1, "runner"),
            at(2, "current"),
            [None, at(3, "parked")],
            at(4, "retired"),
        )
    };
    for (level, name) in ["event loop", "runner", "current", "parked", "retired"]
        .into_iter()
        .enumerate()
    {
        assert_eq!(
            message(sources(level)),
            Some(format!("presentation surface failed: {name}"))
        );
    }
}

#[test]
fn capture_renderer_errors_keep_portable_causes_and_distinct_limits() {
    let runtime = RuntimeError::Geometry(crate::GeometryError::Negative);
    assert_eq!(
        capture_render_error(RenderError::Drawing(crate::SceneError::Geometry(
            crate::GeometryError::Negative
        ))),
        crate::CaptureError::Runtime(runtime)
    );
    assert_eq!(
        capture_render_error(RenderError::Drawing(crate::SceneError::InvalidColor)),
        crate::CaptureError::Drawing(crate::DrawError::Scene(crate::SceneError::InvalidColor))
    );
    assert_eq!(
        capture_render_error(RenderError::Unconfigured),
        crate::CaptureError::SurfaceUnavailable
    );
    assert_eq!(
        capture_render_error(RenderError::Limit(crate::LimitError::FrameSize {
            width: 10000,
            height: 10000
        })),
        crate::CaptureError::Limit(crate::LimitError::FrameSize {
            width: 10000,
            height: 10000
        })
    );
    for limit in [
        crate::LimitError::SurfaceExtent {
            width: 10000,
            height: 2,
            max: 8192,
        },
        crate::LimitError::VertexCount,
    ] {
        let diagnostic = RenderError::Limit(limit);
        assert_eq!(
            capture_render_error(diagnostic.clone()),
            crate::CaptureError::Backend(diagnostic.to_string())
        );
    }
}

struct ShutdownSource {
    cause: RuntimeError,
    callbacks: std::rc::Rc<std::cell::Cell<usize>>,
}
impl crate::Component for ShutdownSource {
    fn update(&mut self, _: &mut crate::UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(
        &self,
        _: &crate::MeasureContext<'_>,
        _: crate::Constraints,
    ) -> Result<crate::Size, RuntimeError> {
        Ok(crate::Size::from([20, 20]))
    }
    fn drag_finished(
        &mut self,
        _: &mut crate::EventContext,
        _: crate::DragOutcome,
    ) -> Result<(), RuntimeError> {
        self.callbacks.set(self.callbacks.get() + 1);
        Err(self.cause.clone())
    }
}
fn pending_shutdown() -> (
    crate::Runtime,
    RuntimeError,
    std::rc::Rc<std::cell::Cell<usize>>,
) {
    let mut runtime = crate::noto_runtime();
    let cause = RuntimeError::from(crate::ApplicationError::from("terminal callback failed"));
    let callbacks = std::rc::Rc::new(std::cell::Cell::new(0));
    runtime
        .set_viewport(crate::Viewport::new(100.0, 100.0, 1.0).unwrap())
        .unwrap();
    let source = runtime
        .mount_tree(crate::Element::new(
            "source",
            ShutdownSource {
                cause: cause.clone(),
                callbacks: callbacks.clone(),
            },
        ))
        .unwrap();
    runtime.flush(runtime.now()).unwrap();
    runtime
        .pointer_input(crate::PointerEvent::new(
            crate::Point::new(5.0, 5.0).unwrap(),
            crate::PointerKind::Press(crate::PointerButton::Primary),
        ))
        .unwrap();
    runtime
        .event(&source, |cx| {
            cx.start_drag(
                crate::DragPayload::new("item"),
                crate::DropOperations::MOVE,
                crate::DragPreview::none(),
            )
        })
        .unwrap()
        .unwrap();
    (runtime, cause, callbacks)
}
#[test]
fn clean_shutdown_preserves_success_and_existing_typed_failure() {
    let mut runtime = crate::noto_runtime();
    assert!(finish_runtime(&mut runtime, Ok(())).is_ok());
    let mut runtime = crate::noto_runtime();
    let prior = RuntimeError::from(crate::ApplicationError::from("initialization failed"));
    assert!(
        matches!(finish_runtime::<()>(&mut runtime, Err(prior.clone().into())), Err(AppError::Runtime(error)) if error == prior)
    );
}
#[test]
fn shutdown_forwards_pending_terminal_failure_once_without_recovery() {
    let (mut runtime, cause, callbacks) = pending_shutdown();
    let error = finish_runtime(&mut runtime, Ok(())).unwrap_err();
    assert!(
        matches!(&error, AppError::Shutdown(shutdown) if shutdown.failure().is_none() && shutdown.errors() == std::slice::from_ref(&cause))
    );
    assert_eq!(
        std::error::Error::source(&error)
            .unwrap()
            .downcast_ref::<RuntimeError>(),
        Some(&cause)
    );
    assert!(!error.is_component_failure());
    assert_eq!(callbacks.get(), 1);
    assert!(finish_runtime(&mut runtime, Ok(())).is_ok());
    assert_eq!(callbacks.get(), 1);
}
#[test]
fn shutdown_preserves_prior_initialization_or_event_loop_failure() {
    for event_loop in [false, true] {
        let (mut runtime, cause, callbacks) = pending_shutdown();
        let prior = if event_loop {
            AppError::EventLoop("loop failed".into())
        } else {
            RuntimeError::from(crate::ApplicationError::from("initialization failed")).into()
        };
        let error = finish_runtime::<()>(&mut runtime, Err(prior)).unwrap_err();
        let source = std::error::Error::source(&error)
            .unwrap()
            .downcast_ref::<AppError>()
            .unwrap();
        assert_eq!(matches!(source, AppError::EventLoop(_)), event_loop);
        let AppError::Shutdown(shutdown) = error else {
            panic!("all terminal causes must be retained")
        };
        let (prior, errors) = shutdown.into_parts();
        let prior = prior.expect("the original failure is retained");
        assert_eq!(errors, [cause]);
        assert_eq!(matches!(prior, AppError::EventLoop(_)), event_loop);
        assert_eq!(
            matches!(prior, AppError::Runtime(RuntimeError::Application(_))),
            !event_loop
        );
        assert_eq!(callbacks.get(), 1);
    }
}
#[test]
fn shutdown_forwards_already_closed_reports_without_repeating_callbacks() {
    let (mut runtime, cause, callbacks) = pending_shutdown();
    runtime.shutdown();
    assert_eq!(callbacks.get(), 1);
    assert!(
        matches!(finish_runtime(&mut runtime, Ok(())), Err(AppError::Shutdown(shutdown)) if shutdown.failure().is_none() && shutdown.errors() == [cause])
    );
    assert!(finish_runtime(&mut runtime, Ok(())).is_ok());
    assert_eq!(callbacks.get(), 1);
}

struct ShutdownFocus(RuntimeError);
impl crate::Component for ShutdownFocus {
    fn update(&mut self, _: &mut crate::UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(
        &self,
        _: &crate::MeasureContext<'_>,
        _: crate::Constraints,
    ) -> Result<crate::Size, RuntimeError> {
        Ok(crate::Size::from([20, 20]))
    }
    fn focusable(&self) -> bool {
        true
    }
    fn focus_lost(&mut self, _: &mut crate::EventContext) -> Result<(), RuntimeError> {
        Err(self.0.clone())
    }
}
#[test]
fn shutdown_keeps_multiple_owned_causes_in_runtime_report_order() {
    let mut runtime = crate::noto_runtime();
    runtime
        .set_viewport(crate::Viewport::new(100.0, 100.0, 1.0).unwrap())
        .unwrap();
    let a = RuntimeError::from(crate::ApplicationError::from("first focus failure"));
    let b = RuntimeError::from(crate::ApplicationError::from("second focus failure"));
    let root = runtime
        .mount_tree(crate::Element::new(
            "root",
            crate::Column::new([
                crate::Element::new("a", ShutdownFocus(a.clone())),
                crate::Element::new("b", ShutdownFocus(b.clone())),
            ]),
        ))
        .unwrap();
    runtime.flush(runtime.now()).unwrap();
    for key in ["a", "b"] {
        let target = runtime.find_descendant(&root, key).unwrap().unwrap();
        runtime.focus(&target).unwrap();
        runtime.clear_focus();
    }
    let error = finish_runtime(&mut runtime, Ok(())).unwrap_err();
    assert_eq!(error.to_string(), "application shutdown cleanup failed");
    assert!(
        matches!(error, AppError::Shutdown(shutdown) if shutdown.failure().is_none() && shutdown.errors() == [a, b])
    );
    assert!(runtime.take_shutdown_errors().is_empty());
}

#[test]
fn only_a_surface_extent_limit_keeps_the_window_alive() {
    let extent = crate::LimitError::SurfaceExtent {
        width: 40_000,
        height: 600,
        max: 16_384,
    };
    assert!(matches!(surface_limit(Ok(())), Ok(None)));
    assert!(matches!(
        surface_limit(Err(RenderError::Limit(extent))),
        Ok(Some(limit)) if limit == extent
    ));
    // Other limits and failures keep their fatal mapping.
    assert!(matches!(
        surface_limit(Err(RenderError::Limit(crate::LimitError::VertexCount))),
        Err(AppError::Limit(crate::LimitError::VertexCount))
    ));
    assert!(matches!(
        surface_limit(Err(RenderError::Surface("lost".into()))),
        Err(AppError::Surface(_))
    ));
}

/// A focused text field in a window of its own, enabled for composition.
fn composing_window() -> Result<(crate::Runtime, NativeState, crate::Signal<String>), AppError> {
    let mut runtime = crate::noto_runtime();
    runtime.set_viewport(crate::Viewport::new(200.0, 100.0, 1.0)?)?;
    let text = runtime.signal(String::new());
    let field = runtime.mount_tree(crate::Element::new(
        "field",
        crate::TextField::new(text.clone()),
    ))?;
    runtime.flush(Duration::ZERO)?;
    runtime.focus(&field)?;
    runtime.flush(Duration::ZERO)?;
    let mut state = NativeState::new(runtime.primary_window());
    state.ime.reconcile(&runtime);
    Ok((runtime, state, text))
}

/// The window system enables the IME once per session, so an `Enabled` that
/// arrives while the window backs off still admits the text that follows.
#[test]
fn an_ime_enabled_during_backoff_commits_text_after_it() -> Result<(), AppError> {
    use winit::event::Ime;
    let (mut runtime, mut state, text) = composing_window()?;
    // The failure cancels the field's session, and the host starts a new one.
    runtime.cancel_input()?;
    assert!(state.ime.reconcile(&runtime));
    state.note_undelivered(&runtime, &WindowEvent::Ime(Ime::Enabled));
    let preedit = Ime::Preedit("a".into(), None);
    state.note_undelivered(&runtime, &WindowEvent::Ime(preedit));
    assert!(state.ime.is_composing(), "key text stays with the IME");
    state.ime.receive(&mut runtime, Ime::Commit("å".into()))?;
    assert_eq!(text.get()?, "å");
    // An event of a session the field has left changes nothing.
    runtime.cancel_input()?;
    state.note_undelivered(&runtime, &WindowEvent::Ime(Ime::Enabled));
    let preedit = Ime::Preedit("stale".into(), None);
    state.note_undelivered(&runtime, &WindowEvent::Ime(preedit));
    assert!(!state.ime.is_composing());
    state.ime.reconcile(&runtime);
    state
        .ime
        .receive(&mut runtime, Ime::Commit("stale".into()))?;
    assert_eq!(text.get()?, "å");
    Ok(())
}

struct Hover(std::rc::Rc<std::cell::Cell<bool>>);
impl crate::Component for Hover {
    fn update(&mut self, _: &mut crate::UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn hover_changed(&mut self, _: &mut crate::EventContext, hovered: bool) {
        self.0.set(hovered);
    }
}

/// The pointer's place is followed through a backoff, so hover and cursor are
/// right when the window recovers without waiting for another move.
#[test]
fn pointer_moves_during_backoff_reach_the_runtime_after_it() -> Result<(), AppError> {
    let mut runtime = crate::noto_runtime();
    runtime.set_viewport(crate::Viewport::new(200.0, 100.0, 1.0)?)?;
    let hovered = std::rc::Rc::new(std::cell::Cell::new(false));
    runtime.mount_tree(crate::Element::new("target", Hover(hovered.clone())))?;
    runtime.flush(Duration::ZERO)?;
    let mut state = NativeState::new(runtime.primary_window());
    let device_id = winit::event::DeviceId::dummy();
    let position = winit::dpi::PhysicalPosition::new(5.0, 5.0);
    state.note_undelivered(
        &runtime,
        &WindowEvent::CursorMoved {
            device_id,
            position,
        },
    );
    assert!(!hovered.get(), "nothing is delivered during the backoff");
    state.motion.flush(&mut runtime)?;
    assert!(hovered.get());
    state.note_undelivered(&runtime, &WindowEvent::CursorLeft { device_id });
    state.motion.flush(&mut runtime)?;
    assert!(!hovered.get());
    Ok(())
}

/// A gain whose leading flush failed is still a gain: the loss that follows
/// releases focus and input.
#[test]
fn a_focus_gain_withheld_by_a_failure_still_ends_with_the_loss() -> Result<(), AppError> {
    let (mut runtime, mut state, _) = composing_window()?;
    state.note_undelivered(&runtime, &WindowEvent::Focused(true));
    assert!(state.window_focused(&mut runtime, false, false)?);
    assert_eq!(runtime.focused(), None);
    Ok(())
}

/// The window system reports modifiers when they change, so the host states
/// them again after a cancellation cleared them.
#[test]
fn input_events_restate_the_held_modifiers() -> Result<(), AppError> {
    use winit::keyboard::ModifiersState;
    let mut runtime = crate::noto_runtime();
    // Before any report the runtime derives them from the held keys.
    HeldModifiers::default().restate(&mut runtime)?;
    runtime.key_input(crate::KeyCode::ShiftLeft, crate::KeyAction::Press)?;
    assert!(runtime.keyboard().modifiers().shift);
    let held = HeldModifiers::reported(ModifiersState::CONTROL.into());
    held.restate(&mut runtime)?;
    runtime.cancel_input()?;
    assert!(!runtime.keyboard().modifiers().control);
    held.restate(&mut runtime)?;
    assert!(runtime.keyboard().modifiers().control);
    assert!(reads_modifiers(&WindowEvent::ModifiersChanged(
        ModifiersState::CONTROL.into()
    )));
    assert!(!reads_modifiers(&WindowEvent::Focused(false)));
    Ok(())
}
