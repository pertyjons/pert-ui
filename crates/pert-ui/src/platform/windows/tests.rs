use super::*;

#[test]
fn close_and_detach_failures_keep_their_typed_cause() {
    use crate::WindowError;
    assert_eq!(
        window_failure(&AppError::Runtime(RuntimeError::Unmounted)),
        WindowError::Runtime(RuntimeError::Unmounted)
    );
    assert_eq!(
        window_failure(&AppError::Drawing(crate::DrawError::Scene(
            crate::SceneError::InvalidColor
        ))),
        WindowError::Drawing(crate::DrawError::Scene(crate::SceneError::InvalidColor))
    );
    assert_eq!(
        window_failure(&AppError::Shape(crate::ShapePrepareError::OutOfRange)),
        WindowError::Shape(crate::ShapePrepareError::OutOfRange)
    );
    assert_eq!(
        window_failure(&AppError::Window("no display".into())),
        WindowError::Creation("no display".into())
    );
    for error in [
        AppError::Surface("lost".into()),
        AppError::Graphics("lost".into()),
        AppError::DeviceLost("lost".into()),
    ] {
        assert_eq!(window_failure(&error), WindowError::Surface("lost".into()));
    }
    assert_eq!(
        window_failure(&AppError::EventLoop("gone".into())),
        WindowError::Cancelled
    );
}

/// A runtime with a detached window, and the root view that window came from.
fn detached_window() -> Result<(crate::Runtime, crate::WidgetId, crate::NativeWindowId), AppError> {
    use crate::{Column, Element, Label, View};
    let mut runtime = crate::noto_runtime();
    let root = runtime.mount_tree(Element::new(
        "root",
        Column::new([
            Element::new("main", Label::new("Main")),
            Element::new(
                "panel",
                View::new(Element::new("detached", Label::new("Away"))),
            ),
        ]),
    ))?;
    let panel = runtime
        .find(&root, &["panel"])?
        .ok_or(RuntimeError::Unmounted)?;
    let prepared = runtime.prepare_detach(&panel, crate::NativeWindowOptions::new("Panel")?)?;
    let detached = runtime.commit_detach(prepared)?;
    Ok((runtime, root, detached))
}

/// A runtime with a detached window, and a widget in each window.
fn two_windows() -> Result<
    (
        crate::Runtime,
        crate::NativeWindowId,
        crate::WidgetId,
        crate::WidgetId,
    ),
    AppError,
> {
    let (runtime, root, detached) = detached_window()?;
    let main = runtime
        .find(&root, &["main"])?
        .ok_or(RuntimeError::Unmounted)?;
    let away = runtime
        .find(&root, &["panel", "detached"])?
        .ok_or(RuntimeError::Unmounted)?;
    Ok((runtime, detached, main, away))
}

/// The host asks why a close would be refused before it closes, so a refusal
/// is never confused with an error of the application's own cleanup.
#[test]
fn a_refused_close_is_known_before_it_is_tried() -> Result<(), AppError> {
    let (mut runtime, root, detached) = detached_window()?;
    let primary = runtime.primary_window();
    runtime.select_window(&primary)?;
    assert_eq!(runtime.detached_close_refusal(), None);
    runtime.set_visible(&root, false)?;
    runtime.select_window(&detached)?;
    assert_eq!(runtime.detached_close_refusal(), Some(RuntimeError::Hidden));
    assert_eq!(runtime.close_detached_window(), Err(RuntimeError::Hidden));
    assert!(runtime.contains_window(&detached));
    runtime.select_window(&primary)?;
    runtime.set_visible(&root, true)?;
    runtime.select_window(&detached)?;
    assert_eq!(runtime.detached_close_refusal(), None);
    runtime.close_detached_window()?;
    assert!(!runtime.contains_window(&detached));
    Ok(())
}

/// Admission's flush waits while any window backs off, not only an
/// affected one: settling visits every visible window.
#[test]
fn any_window_in_backoff_stops_admissions_flush() -> Result<(), AppError> {
    let (runtime, detached, ..) = two_windows()?;
    let main = NativeState::new(runtime.primary_window());
    let mut other = NativeState::new(detached);
    let now = Duration::from_secs(1);
    assert!(!backing_off([&main, &other], now));
    other.component_recovery.retry_at = Some(now + Duration::from_millis(100));
    assert!(backing_off([&main, &other], now));
    assert!(backing_off([&other, &main], now));
    assert!(!backing_off(
        [&main, &other],
        now + Duration::from_millis(100)
    ));
    Ok(())
}

/// A close forgets what the windows it would discard recorded to focus
/// on reactivation, whatever its decision, and only those.
#[test]
fn a_close_forgets_the_affected_windows_reactivation_records() -> Result<(), AppError> {
    let (runtime, detached, main_widget, away) = two_windows()?;
    let mut main = NativeState::new(runtime.primary_window());
    let mut other = NativeState::new(detached.clone());
    main.restore_focus = Some(main_widget.clone());
    other.restore_focus = Some(away);
    let affected = crate::app::close::affected_roots(&runtime, &detached);
    forget_reactivation([&mut main, &mut other], &affected);
    assert_eq!(main.restore_focus, Some(main_widget));
    assert_eq!(other.restore_focus, None);
    let affected = crate::app::close::affected_roots(&runtime, &runtime.primary_window());
    forget_reactivation([&mut main, &mut other], &affected);
    assert_eq!(main.restore_focus, None);
    Ok(())
}

/// Retiring a closed window keeps its pending recovery error for `run`
/// to return at exit; a surviving window keeps its own.
#[test]
fn retiring_a_closed_window_keeps_its_pending_error() -> Result<(), AppError> {
    let (mut runtime, detached, ..) = two_windows()?;
    let mut states = std::collections::HashMap::new();
    let mut closed = NativeState::new(detached.clone());
    closed.component_recovery.error = Some(AppError::Drawing(crate::DrawError::Scene(
        crate::SceneError::InvalidColor,
    )));
    let mut surviving = NativeState::new(runtime.primary_window());
    surviving.component_recovery.error = Some(AppError::Runtime(RuntimeError::BorrowConflict));
    states.insert(1_u8, closed);
    states.insert(2_u8, surviving);
    let mut kept = None;
    retire_closed(&mut states, &runtime, &mut kept);
    assert_eq!(states.len(), 2, "both windows are open");
    assert!(kept.is_none());

    runtime.redock(&detached)?;
    retire_closed(&mut states, &runtime, &mut kept);
    assert_eq!(states.keys().copied().collect::<Vec<_>>(), [2]);
    assert!(matches!(
        kept,
        Some(AppError::Drawing(crate::DrawError::Scene(
            crate::SceneError::InvalidColor
        )))
    ));
    assert!(matches!(
        states[&2].component_recovery.error,
        Some(AppError::Runtime(RuntimeError::BorrowConflict))
    ));

    // Only the first is kept; selection among several is unspecified.
    let mut later = NativeState::new(detached);
    later.component_recovery.error = Some(AppError::Runtime(RuntimeError::Exhausted));
    states.insert(3, later);
    retire_closed(&mut states, &runtime, &mut kept);
    assert!(matches!(
        kept,
        Some(AppError::Drawing(crate::DrawError::Scene(
            crate::SceneError::InvalidColor
        )))
    ));
    Ok(())
}
