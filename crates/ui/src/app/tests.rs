use super::*;
use crate::{GeometryError, Size};

fn app() -> App {
    App::new("Test", |_| Ok(()))
}
fn empty(result: Result<App, RuntimeError>) -> bool {
    matches!(result, Err(RuntimeError::Geometry(GeometryError::Empty)))
}
fn inverted(result: Result<App, RuntimeError>) -> bool {
    matches!(
        result,
        Err(RuntimeError::Geometry(GeometryError::InvertedBounds))
    )
}

#[test]
fn a_renderer_drawing_error_is_recovered_as_a_component_failure() {
    let error = AppError::from_renderer(crate::platform::presenter::RenderError::Drawing(
        crate::SceneError::InvalidColor,
    ));
    assert!(matches!(
        error,
        AppError::Drawing(DrawError::Scene(crate::SceneError::InvalidColor))
    ));
    assert!(error.is_component_failure());
    // A shape the renderer cannot prepare keeps its typed cause and is
    // recovered the same way.
    for cause in [
        crate::ShapePrepareError::OutOfRange,
        crate::ShapePrepareError::BorderNotAllowed,
    ] {
        let error = AppError::from_renderer(crate::platform::presenter::RenderError::Shape(cause));
        assert!(matches!(error, AppError::Shape(inner) if inner == cause));
        assert!(error.is_component_failure());
        assert_eq!(error.to_string(), cause.to_string());
    }
    for fatal in [
        crate::platform::presenter::RenderError::Graphics("device".into()),
        crate::platform::presenter::RenderError::UnsupportedGraphics("adapter".into()),
        crate::platform::presenter::RenderError::Surface("surface".into()),
    ] {
        assert!(!AppError::from_renderer(fatal).is_component_failure());
    }

    // Unresolved external texture from either GPU or CPU rendering is a
    // recoverable component failure (AppError::Drawing), never AppError::Graphics.
    let tex_id = crate::ExternalTextureId::from_raw(42).unwrap();
    let gpu_unresolved = AppError::from_renderer(crate::platform::presenter::RenderError::Drawing(
        crate::SceneError::UnresolvedExternalTexture(tex_id),
    ));
    assert!(matches!(
        gpu_unresolved,
        AppError::Drawing(DrawError::Scene(
            crate::SceneError::UnresolvedExternalTexture(id)
        )) if id == tex_id
    ));
    assert!(gpu_unresolved.is_component_failure());
    #[cfg(feature = "cpu")]
    {
        let cpu_err =
            crate::cpu::CpuRenderError::from(crate::SceneError::UnresolvedExternalTexture(tex_id));
        let capture_render = crate::CaptureRenderError::from(cpu_err);
        let capture_err = crate::CaptureError::from(capture_render);
        assert_eq!(
            capture_err,
            crate::CaptureError::Drawing(DrawError::Scene(
                crate::SceneError::UnresolvedExternalTexture(tex_id)
            ))
        );
    }
}

#[test]
fn a_runtime_error_has_one_form_whichever_path_it_takes() {
    let runtime = RuntimeError::Geometry(GeometryError::NonFinite);
    let paths = [
        AppError::from(runtime.clone()),
        AppError::from(DrawError::Runtime(runtime.clone())),
        AppError::from(GeometryError::NonFinite),
        AppError::from_renderer(crate::platform::presenter::RenderError::Drawing(
            crate::SceneError::Geometry(GeometryError::NonFinite),
        )),
    ];
    for error in paths {
        assert!(
            matches!(&error, AppError::Runtime(inner) if *inner == runtime),
            "{error:?}"
        );
        // `Runner::fail` recovers every form a component failure can take.
        assert!(error.is_component_failure());
    }
    let binding = AppError::from(crate::BindingError::DuplicateParameter);
    assert!(matches!(
        binding,
        AppError::Runtime(RuntimeError::Binding(
            crate::BindingError::DuplicateParameter
        ))
    ));
    assert!(binding.is_component_failure());
    let application = AppError::from(crate::ApplicationError::new(std::fmt::Error));
    assert!(matches!(
        application,
        AppError::Runtime(RuntimeError::Application(_))
    ));
    assert!(application.is_component_failure());
}

#[test]
fn renderer_limits_stay_typed_and_are_not_component_failures() {
    let limit = crate::LimitError::SurfaceExtent {
        width: 20_000,
        height: 10,
        max: 16_384,
    };
    let error = AppError::from_renderer(crate::platform::presenter::RenderError::Limit(limit));
    assert!(matches!(&error, AppError::Limit(inner) if *inner == limit));
    assert!(!error.is_component_failure());
    assert_eq!(error.to_string(), limit.to_string());
}

#[test]
fn a_failed_report_keeps_the_failure_and_its_cause_once() {
    use std::error::Error as _;
    let failure = AppError::from(DrawError::Scene(crate::SceneError::InvalidColor));
    let error = AppError::ErrorReporting {
        failure: Box::new(failure),
        io: std::io::Error::other("stderr closed"),
    };
    assert_eq!(
        error.to_string(),
        "could not report a failure to standard error: \
             color channels must be finite and within 0..=1"
    );
    let source = error.source().expect("the write error");
    assert_eq!(source.to_string(), "stderr closed");
    assert!(!error.to_string().contains(&source.to_string()));
}

/// Records, when dropped, whether its signal's runtime had shut down.
struct Observed {
    signal: std::rc::Rc<std::cell::RefCell<Option<crate::Signal<i32>>>>,
    closed: std::rc::Rc<std::cell::Cell<Option<bool>>>,
}
impl Drop for Observed {
    fn drop(&mut self) {
        let result = self
            .signal
            .borrow()
            .as_ref()
            .map(|signal| matches!(signal.get(), Err(RuntimeError::Closed)));
        self.closed.set(result);
    }
}

/// New-behavior test (P11) 5: the native runner's erased owner, dropped
/// with its runtime still open, drops the runtime first, so the state
/// and the value a callback captured both find it closed. Named
/// assertion: both record `Some(true)`. Mutation checked: `lifecycle`
/// declared before `host` in `Running` (both record `Some(false)`).
#[test]
fn the_erased_native_owner_drops_the_state_after_the_runtime() -> Result<(), AppError> {
    let state = std::rc::Rc::new(std::cell::Cell::new(None));
    let captured = std::rc::Rc::new(std::cell::Cell::new(None));
    let captured_signal = std::rc::Rc::new(std::cell::RefCell::new(None));
    let records = state.clone();
    let fill_captured = captured_signal.clone();
    let app = App::new("drop", move |ui| {
        *fill_captured.borrow_mut() = Some(ui.signal(0));
        Ok(Observed {
            signal: std::rc::Rc::new(std::cell::RefCell::new(Some(ui.signal(0)))),
            closed: records,
        })
    });
    let kept = Observed {
        signal: captured_signal,
        closed: captured.clone(),
    };
    let app = app.fonts(crate::noto_fonts()).on_error(move |_, _, _| {
        let _kept = &kept;
        ErrorAction::Exit
    });
    let running = Running::from(app.start()?);
    assert_eq!((state.get(), captured.get()), (None, None));
    drop(running);
    assert_eq!((state.get(), captured.get()), (Some(true), Some(true)));
    Ok(())
}

#[test]
fn main_window_geometry_defaults_and_validates() {
    assert_eq!(app().window, MainWindow::default());
    assert!(empty(app().size(Size::from([0, 480]))));
    assert!(empty(app().min_size(Size::from([640, 0]))));
    let bounded = app()
        .size(Size::from([1280, 800]))
        .and_then(|app| app.min_size(Size::from([640, 400])))
        .and_then(|app| app.max_size(Size::from([1920, 1200])))
        .unwrap()
        .resizable(false);
    assert_eq!(bounded.window.size, Size::from([1280, 800]));
    assert_eq!(bounded.window.min, Some(Size::from([640, 400])));
    assert_eq!(bounded.window.max, Some(Size::from([1920, 1200])));
    assert!(!bounded.window.resizable);
    // A minimum above the maximum is refused in either order.
    assert!(inverted(
        app()
            .max_size(Size::from([800, 600]))
            .and_then(|app| app.min_size(Size::from([900, 400])))
    ));
    assert!(inverted(
        app()
            .min_size(Size::from([640, 700]))
            .and_then(|app| app.max_size(Size::from([800, 600])))
    ));
}

#[test]
fn app_fonts_last_call_wins() -> Result<(), AppError> {
    let swapped = crate::FontSource::fixed(
        crate::FontData::from_static(pert_ui_noto::SANS_MONO),
        crate::FontData::from_static(pert_ui_noto::SANS),
    )?;
    let label_width = |runtime: &Runtime| {
        runtime
            .inspect()
            .components
            .iter()
            .find(|c| c.key == "label")
            .and_then(|c| c.details.box_model.border_box)
            .expect("label laid out")[2]
    };
    // A later fixed source overrides an earlier empty source.
    let app = App::new("fonts-fixed", |ui| {
        ui.mount_tree(crate::Element::new(
            "row",
            crate::Row::new([crate::Element::new("label", crate::Label::new("iiiii"))]),
        ))?;
        Ok(())
    })
    .fonts(crate::FontSource::none())
    .fonts(swapped.clone())
    .headless()?;
    let swapped_width = label_width(app.runtime());
    app.shutdown()?;

    let noto_app = App::new("fonts-noto", |ui| {
        ui.mount_tree(crate::Element::new(
            "row",
            crate::Row::new([crate::Element::new("label", crate::Label::new("iiiii"))]),
        ))?;
        Ok(())
    })
    .fonts(crate::noto_fonts())
    .headless()?;
    let noto_width = label_width(noto_app.runtime());
    noto_app.shutdown()?;
    // Narrow 'i' glyphs are wider in monospace than in proportional sans.
    assert!(swapped_width > noto_width);

    // Conversely, a later empty source overrides an earlier fixed source.
    let missing = App::new("fonts-none", |_| Ok(()))
        .fonts(swapped)
        .fonts(crate::FontSource::none())
        .headless();
    assert!(matches!(
        missing,
        Err(AppError::Runtime(RuntimeError::Text(
            crate::TextError::NoFont
        )))
    ));
    Ok(())
}

#[test]
fn startup_requires_both_body_and_monospace_and_preserves_shutdown_order() -> Result<(), AppError> {
    // Neither role set fails with NoFont and shuts down the runtime before
    // dropping the returned state and callback captures.
    let state_closed = std::rc::Rc::new(std::cell::Cell::new(None));
    let captured_closed = std::rc::Rc::new(std::cell::Cell::new(None));
    let captured_signal = std::rc::Rc::new(std::cell::RefCell::new(None));
    let record_state = state_closed.clone();
    let fill_captured = captured_signal.clone();
    let kept = Observed {
        signal: captured_signal,
        closed: captured_closed.clone(),
    };
    let result = App::new("missing-both", move |ui| {
        *fill_captured.borrow_mut() = Some(ui.signal(0));
        Ok(Observed {
            signal: std::rc::Rc::new(std::cell::RefCell::new(Some(ui.signal(0)))),
            closed: record_state,
        })
    })
    .fonts(crate::FontSource::none())
    .on_error(move |_, _, _| {
        let _kept = &kept;
        ErrorAction::Exit
    })
    .headless();
    assert!(matches!(
        result,
        Err(AppError::Runtime(RuntimeError::Text(
            crate::TextError::NoFont
        )))
    ));
    assert_eq!(
        (state_closed.get(), captured_closed.get()),
        (Some(true), Some(true))
    );

    // Setting only Body (leaving Monospace absent) still fails startup.
    let body_only = App::new("body-only", |ui| {
        let sans = ui
            .fonts()
            .register(crate::FontData::from_static(pert_ui_noto::SANS))?;
        ui.fonts().set_default(crate::FontRole::Body, sans)?;
        Ok(())
    })
    .fonts(crate::FontSource::none())
    .headless();
    assert!(matches!(
        body_only,
        Err(AppError::Runtime(RuntimeError::Text(
            crate::TextError::NoFont
        )))
    ));

    // Setting only Monospace (leaving Body absent) still fails startup.
    let mono_only = App::new("mono-only", |ui| {
        let mono = ui
            .fonts()
            .register(crate::FontData::from_static(pert_ui_noto::SANS_MONO))?;
        ui.fonts().set_default(crate::FontRole::Monospace, mono)?;
        Ok(())
    })
    .fonts(crate::FontSource::none())
    .headless();
    assert!(matches!(
        mono_only,
        Err(AppError::Runtime(RuntimeError::Text(
            crate::TextError::NoFont
        )))
    ));

    // Setting both Body and Monospace during initialization succeeds.
    let both = App::new("both-set", |ui| {
        let sans = ui
            .fonts()
            .register(crate::FontData::from_static(pert_ui_noto::SANS))?;
        let mono = ui
            .fonts()
            .register(crate::FontData::from_static(pert_ui_noto::SANS_MONO))?;
        ui.fonts().set_default(crate::FontRole::Body, sans)?;
        ui.fonts().set_default(crate::FontRole::Monospace, mono)?;
        ui.mount_tree(crate::Element::new("label", crate::Label::new("Ready")))?;
        Ok(())
    })
    .fonts(crate::FontSource::none())
    .headless()?;
    both.shutdown()?;

    // A cleanup failure during startup NoFont shutdown wraps both causes in
    // AppError::Shutdown with NoFont as the preceding failure.
    struct FailingDragEnd;
    impl crate::Component for FailingDragEnd {
        fn update(&mut self, _: &mut crate::UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn measure(
            &self,
            _: &crate::MeasureContext<'_>,
            _: crate::Constraints,
        ) -> Result<Size, RuntimeError> {
            Ok(Size::new(20.0, 20.0)?)
        }
        fn drag_finished(
            &mut self,
            _: &mut crate::EventContext,
            _: crate::DragOutcome,
        ) -> Result<(), RuntimeError> {
            Err(crate::ApplicationError::from("cleanup").into())
        }
    }
    let shutdown_result = App::new("missing-with-cleanup-error", |ui| {
        let id = ui.mount_tree(crate::Element::new("failing", FailingDragEnd))?;
        ui.flush(std::time::Duration::ZERO)?;
        ui.pointer_input(crate::PointerEvent::new(
            crate::Point::new(5.0, 5.0)?,
            crate::PointerKind::Press(crate::PointerButton::Primary),
        ))?;
        ui.event(&id, |cx| {
            cx.start_drag(
                crate::DragPayload::new("item"),
                crate::DropOperations::MOVE,
                crate::DragPreview::none(),
            )
        })??;
        Ok(())
    })
    .fonts(crate::FontSource::none())
    .headless();
    let Err(AppError::Shutdown(shutdown)) = shutdown_result else {
        panic!("expected AppError::Shutdown");
    };
    assert!(matches!(
        shutdown.failure(),
        Some(AppError::Runtime(RuntimeError::Text(
            crate::TextError::NoFont
        )))
    ));
    assert_eq!(shutdown.errors().len(), 1);
    Ok(())
}
