//! Painting once the interface has settled.

use super::*;

struct PendingUpdatesPainter {
    paints: Rc<Cell<usize>>,
}
impl Component for PendingUpdatesPainter {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn paint(&self, _: &mut Painter) -> Result<(), DrawError> {
        self.paints.set(self.paints.get() + 1);
        Err(DrawError::PendingUpdates)
    }
}

#[test]
fn paint_settled_does_not_spin_on_component_pending_updates() {
    use crate::host::{DEFAULT_SETTLE_FLUSHES, paint_settled};
    let mut ui = runtime_with_viewport();
    let paints = Rc::new(Cell::new(0));
    ui.mount_tree(Element::new(
        "bad",
        PendingUpdatesPainter {
            paints: Rc::clone(&paints),
        },
    ))
    .unwrap();
    let primary = ui.primary_window();
    let err = paint_settled(&mut ui, &primary, Duration::ZERO, DEFAULT_SETTLE_FLUSHES).unwrap_err();
    assert_eq!(err, DrawError::PendingUpdates);
    assert_eq!(
        paints.get(),
        1,
        "component-originated PendingUpdates must not loop without due runtime work"
    );
}

#[test]
fn paint_settled_handles_window_reselection_retirement_foreign_and_clamped_now() {
    use crate::host::{DEFAULT_SETTLE_FLUSHES, paint_settled};

    let mut ui = runtime_with_viewport();
    let root = ui
        .mount_tree(Element::new(
            "root",
            FixedPlacementHost::new(
                vec![
                    ("stay", Rect::new(0.0, 0.0, 60.0, 40.0).unwrap()),
                    ("detach", Rect::new(60.0, 0.0, 60.0, 40.0).unwrap()),
                ],
                vec![
                    Element::new("stay", AccentBox),
                    Element::new("detach", AccentBox),
                ],
            ),
        ))
        .unwrap();
    ui.flush(Duration::from_millis(10)).unwrap();

    // Passing a timestamp earlier than runtime.now() clamps instead of TimeReversed.
    let primary = ui.primary_window();
    assert!(
        paint_settled(&mut ui, &primary, Duration::ZERO, DEFAULT_SETTLE_FLUSHES)
            .unwrap()
            .is_some()
    );
    assert_eq!(ui.now(), Duration::from_millis(10));

    // Zero flush budget paints directly when settled.
    assert!(
        paint_settled(&mut ui, &primary, Duration::from_millis(10), 0)
            .unwrap()
            .is_some()
    );

    // Detach a second window so we can test reselection and retirement.
    let child = ui.find(&root, &["detach"]).unwrap().unwrap();
    let prepared = ui
        .prepare_detach(&child, NativeWindowOptions::new("Second").unwrap())
        .unwrap();
    let second = ui.commit_detach(prepared).unwrap();
    ui.select_window(&second).unwrap();
    ui.set_viewport(Viewport::from_physical(PhysicalExtent::new(100, 60), 1.0).unwrap())
        .unwrap();
    ui.select_window(&primary).unwrap();

    // Interval callback switches to `second` once during flush -> paint_settled reselects `primary` and paints.
    let bounces = Rc::new(Cell::new(1_usize));
    let other = second.clone();
    let bounces_ref = Rc::clone(&bounces);
    let interval = ui
        .start_interval(Duration::from_millis(1), move |ui| {
            let left = bounces_ref.get();
            if left > 0 {
                bounces_ref.set(left - 1);
                ui.select_window(&other)?;
            }
            Ok(())
        })
        .unwrap();

    let scene = paint_settled(
        &mut ui,
        &primary,
        Duration::from_millis(11),
        DEFAULT_SETTLE_FLUSHES,
    )
    .unwrap();
    assert!(scene.is_some());
    assert_eq!(ui.current_window(), primary);
    assert_eq!(bounces.get(), 0);

    // Callback switches away on the final allowed flush -> returns Ok(None).
    bounces.set(1);
    let scene = paint_settled(&mut ui, &primary, Duration::from_millis(12), 1).unwrap();
    assert!(scene.is_none());
    assert_eq!(bounces.get(), 0);
    assert_eq!(ui.current_window(), primary);
    drop(interval);

    // Callback retires `second` during flush -> paint_settled returns Ok(None).
    let retire = second.clone();
    let retire_interval = ui
        .start_interval(Duration::from_millis(1), move |ui| {
            ui.redock(&retire)?;
            Ok(())
        })
        .unwrap();
    let scene = paint_settled(
        &mut ui,
        &second,
        Duration::from_millis(13),
        DEFAULT_SETTLE_FLUSHES,
    )
    .unwrap();
    assert!(scene.is_none());
    drop(retire_interval);

    // Already-retired window -> paint_settled returns Ok(None) immediately.
    assert!(
        paint_settled(
            &mut ui,
            &second,
            Duration::from_millis(13),
            DEFAULT_SETTLE_FLUSHES
        )
        .unwrap()
        .is_none()
    );

    // Foreign runtime window -> typed ForeignRuntime error, not Ok(None).
    let foreign_ui = runtime_with_viewport();
    let foreign = foreign_ui.primary_window();
    assert_eq!(
        paint_settled(
            &mut ui,
            &foreign,
            Duration::from_millis(10),
            DEFAULT_SETTLE_FLUSHES
        ),
        Err(DrawError::Runtime(RuntimeError::ForeignRuntime))
    );
}

#[test]
fn paint_flushed_avoids_extra_flush_and_settles_due_pending_updates() {
    use crate::host::{DEFAULT_SETTLE_FLUSHES, paint_flushed};

    let mut ui = runtime_with_viewport();
    ui.mount_tree(Element::new("box", AccentBox)).unwrap();
    ui.flush(Duration::ZERO).unwrap();
    let primary = ui.primary_window();

    // Queue a deferred task whose flush is NOT needed for painting the already-settled scene.
    let ran = Rc::new(Cell::new(false));
    let ran_ref = Rc::clone(&ran);
    let _task = ui
        .defer(move |_| {
            ran_ref.set(true);
            Ok(())
        })
        .unwrap();

    // Wait: a deferred task does not block paint() unless it dirtied the scene;
    // paint_flushed paints first without running an extra flush!
    let scene = paint_flushed(
        &mut ui,
        &primary,
        Duration::ZERO,
        DEFAULT_SETTLE_FLUSHES - 1,
    )
    .unwrap();
    assert!(scene.is_some());
    assert!(
        !ran.get(),
        "paint_flushed must not perform an extra flush when paint() already succeeds"
    );

    // Dirty the scene via a signal so paint() returns PendingUpdates with due work:
    // paint_flushed now flushes and settles cleanly.
    ui.flush(Duration::ZERO).unwrap();
    assert!(ran.get());
    let flag = ui.signal(0_u32);
    struct DirtyOnRead(Signal<u32>);
    impl Component for DirtyOnRead {
        fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
            let _ = cx.read(&self.0)?;
            Ok(())
        }
    }
    ui.mount_tree(Element::new("dirty", DirtyOnRead(flag.clone())))
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    flag.set(1).unwrap();
    let scene = paint_flushed(
        &mut ui,
        &primary,
        Duration::ZERO,
        DEFAULT_SETTLE_FLUSHES - 1,
    )
    .unwrap();
    assert!(scene.is_some());
}
