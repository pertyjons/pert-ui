//! Drags across the interface and the host.

use super::*;

struct UnarmedHandlingControl;
impl Component for UnarmedHandlingControl {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn pointer_input(
        &mut self,
        _: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        match event.kind() {
            PointerKind::Move | PointerKind::Release(_) => Ok(InputOutcome::Handled),
            _ => Ok(InputOutcome::Ignored),
        }
    }
}

struct FailingPressControl;
impl Component for FailingPressControl {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn pointer_input(
        &mut self,
        _: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        if matches!(event.kind(), PointerKind::Press(_)) {
            return Err(RuntimeError::Application(crate::ApplicationError::new(
                std::io::Error::other("press boom"),
            )));
        }
        Ok(InputOutcome::Ignored)
    }
}

#[test]
fn host_drag_cannot_be_stolen_by_unarmed_handled_mixed_buttons_failing_press_or_detach() {
    let mut ui = runtime_with_viewport();
    let releases = Rc::new(Cell::new(0));
    let root = ui
        .mount_tree(
            Element::new(
                "root",
                FixedPlacementHost::new(
                    vec![
                        ("unarmed", Rect::new(0.0, 0.0, 40.0, 40.0).unwrap()),
                        ("capture", Rect::new(40.0, 0.0, 40.0, 40.0).unwrap()),
                        ("fail", Rect::new(0.0, 40.0, 40.0, 40.0).unwrap()),
                        ("detachable", Rect::new(40.0, 40.0, 40.0, 40.0).unwrap()),
                    ],
                    vec![
                        Element::new("unarmed", UnarmedHandlingControl),
                        Element::new(
                            "capture",
                            CapturingControl {
                                releases: Rc::clone(&releases),
                            },
                        ),
                        Element::new("fail", FailingPressControl),
                        Element::new("detachable", AccentBox),
                    ],
                ),
            )
            .with_pass_through(true),
        )
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();

    let empty = Point::new(100.0, 40.0).unwrap();
    let on_unarmed = Point::new(10.0, 10.0).unwrap();
    let on_capture = Point::new(50.0, 10.0).unwrap();
    let on_fail = Point::new(10.0, 50.0).unwrap();
    let on_detachable = Point::new(50.0, 50.0).unwrap();

    // 1. Host press in empty pass-through space dragged over & released on a
    // control returning Handled on unarmed Move and Release.
    assert!(
        !ui.dispatch_pointer(PointerEvent::new(
            empty,
            PointerKind::Press(PointerButton::Primary),
        ))
        .unwrap()
        .claimed_by_ui
    );
    let drag_move = ui
        .dispatch_pointer(PointerEvent::new(on_unarmed, PointerKind::Move))
        .unwrap();
    assert!(!drag_move.claimed_by_ui);
    let drag_release = ui
        .dispatch_pointer(PointerEvent::new(
            on_unarmed,
            PointerKind::Release(PointerButton::Primary),
        ))
        .unwrap();
    assert!(!drag_release.claimed_by_ui);

    // 2. Mixed buttons: host holds Secondary in empty space, then Primary
    // presses a capturing UI control. Secondary's release stays unclaimed.
    assert!(
        !ui.dispatch_pointer(PointerEvent::new(
            empty,
            PointerKind::Press(PointerButton::Secondary),
        ))
        .unwrap()
        .claimed_by_ui
    );
    assert!(
        ui.dispatch_pointer(PointerEvent::new(
            on_capture,
            PointerKind::Press(PointerButton::Primary),
        ))
        .unwrap()
        .claimed_by_ui
    );
    assert!(ui.interaction_state().pointer_captured);
    assert!(
        !ui.dispatch_pointer(PointerEvent::new(
            on_capture,
            PointerKind::Release(PointerButton::Secondary),
        ))
        .unwrap()
        .claimed_by_ui
    );
    assert!(
        ui.dispatch_pointer(PointerEvent::new(
            empty,
            PointerKind::Release(PointerButton::Primary),
        ))
        .unwrap()
        .claimed_by_ui
    );
    assert_eq!(releases.get(), 1);

    // 3. Failing press callback on a UI control still latches button ownership.
    assert!(
        ui.dispatch_pointer(PointerEvent::new(
            on_fail,
            PointerKind::Press(PointerButton::Primary),
        ))
        .is_err()
    );
    assert!(ui.interaction_state().pointer_buttons_claimed);
    assert!(
        ui.dispatch_pointer(PointerEvent::new(empty, PointerKind::Move))
            .unwrap()
            .claimed_by_ui
    );
    assert!(
        ui.dispatch_pointer(PointerEvent::new(
            empty,
            PointerKind::Release(PointerButton::Primary),
        ))
        .unwrap()
        .claimed_by_ui
    );
    assert!(!ui.interaction_state().pointer_buttons_claimed);

    // 4. Detaching a hovered panel while holding a host-owned button does not
    // hijack the host button's release.
    assert!(
        !ui.dispatch_pointer(PointerEvent::new(
            empty,
            PointerKind::Press(PointerButton::Primary),
        ))
        .unwrap()
        .claimed_by_ui
    );
    assert!(
        !ui.dispatch_pointer(PointerEvent::new(on_detachable, PointerKind::Move))
            .unwrap()
            .claimed_by_ui
    );
    let detachable = ui.find(&root, &["detachable"]).unwrap().unwrap();
    let prepared = ui
        .prepare_detach(&detachable, NativeWindowOptions::new("Detached").unwrap())
        .unwrap();
    let detached = ui.commit_detach(prepared).unwrap();
    let primary = ui.primary_window();
    ui.select_window(&primary).unwrap();
    assert!(
        !ui.dispatch_pointer(PointerEvent::new(
            empty,
            PointerKind::Release(PointerButton::Primary),
        ))
        .unwrap()
        .claimed_by_ui
    );
    ui.redock(&detached).unwrap();
}

struct DragSourceBox {
    armed: Option<Point>,
}
impl Component for DragSourceBox {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        match event.kind() {
            PointerKind::Press(PointerButton::Primary) => {
                self.armed = Some(event.position());
                cx.capture_pointer()?;
                Ok(InputOutcome::Handled)
            }
            PointerKind::Move => {
                if let Some(start) = self.armed
                    && event.position().distance(start) >= crate::DRAG_THRESHOLD
                {
                    self.armed = None;
                    cx.start_drag(
                        crate::DragPayload::new(42_u32),
                        crate::DropOperations::MOVE,
                        crate::DragPreview::none(),
                    )?;
                }
                Ok(InputOutcome::Handled)
            }
            PointerKind::Release(PointerButton::Primary) => {
                self.armed = None;
                Ok(InputOutcome::Handled)
            }
            _ => Ok(InputOutcome::Ignored),
        }
    }
}

struct DropTargetBox {
    drops: Rc<Cell<usize>>,
}
impl Component for DropTargetBox {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn drag_event(
        &mut self,
        _: &mut EventContext,
        event: &crate::DragEvent,
    ) -> Result<crate::DropResponse, RuntimeError> {
        if event.phase() == crate::DragPhase::Drop {
            self.drops.set(self.drops.get() + 1);
        }
        Ok(crate::DropResponse::Accepted(crate::DropOperation::Move))
    }
}

#[test]
fn drag_session_arbitration_and_pass_through_drop_target_redescription() {
    let mut ui = runtime_with_viewport();
    let drops = Rc::new(Cell::new(0));
    let root = ui
        .mount_tree(
            Element::new(
                "root",
                FixedPlacementHost::new(
                    vec![
                        ("source", Rect::new(0.0, 0.0, 30.0, 30.0).unwrap()),
                        ("target", Rect::new(40.0, 0.0, 40.0, 40.0).unwrap()),
                    ],
                    vec![
                        Element::new("source", DragSourceBox { armed: None }),
                        Element::new(
                            "target",
                            DropTargetBox {
                                drops: Rc::clone(&drops),
                            },
                        ),
                    ],
                ),
            )
            .with_pass_through(true),
        )
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();

    let empty = Point::new(100.0, 60.0).unwrap();
    let on_source = Point::new(10.0, 10.0).unwrap();
    let on_target = Point::new(55.0, 15.0).unwrap();

    // Host holds Secondary in empty space while UI starts a Primary drag.
    assert!(
        !ui.dispatch_pointer(PointerEvent::new(
            empty,
            PointerKind::Press(PointerButton::Secondary),
        ))
        .unwrap()
        .claimed_by_ui
    );
    assert!(
        ui.dispatch_pointer(PointerEvent::new(
            on_source,
            PointerKind::Press(PointerButton::Primary),
        ))
        .unwrap()
        .claimed_by_ui
    );
    assert!(
        ui.dispatch_pointer(PointerEvent::new(on_target, PointerKind::Move))
            .unwrap()
            .claimed_by_ui
    );
    assert!(ui.interaction_state().dragging);

    // Releasing the host-owned Secondary button during the UI drag must stay unclaimed.
    assert!(
        !ui.dispatch_pointer(PointerEvent::new(
            on_target,
            PointerKind::Release(PointerButton::Secondary),
        ))
        .unwrap()
        .claimed_by_ui
    );
    assert!(ui.interaction_state().dragging);

    // Enabling pass_through on the target beneath the stationary pointer skips it on Drop.
    ui.reconcile_children(
        &root,
        vec![
            Element::new("source", DragSourceBox { armed: None }),
            Element::new(
                "target",
                DropTargetBox {
                    drops: Rc::clone(&drops),
                },
            )
            .with_pass_through(true),
        ],
    )
    .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    assert!(
        ui.dispatch_pointer(PointerEvent::new(
            on_target,
            PointerKind::Release(PointerButton::Primary),
        ))
        .unwrap()
        .claimed_by_ui
    );
    assert!(!ui.interaction_state().dragging);
    assert_eq!(
        drops.get(),
        0,
        "target turned pass-through under stationary drag must not receive Drop"
    );

    // Start a second drag while target is pass-through, then disable pass-through
    // beneath the stationary pointer -> Drop now reaches the target.
    ui.dispatch_pointer(PointerEvent::new(
        on_source,
        PointerKind::Press(PointerButton::Primary),
    ))
    .unwrap();
    ui.dispatch_pointer(PointerEvent::new(on_target, PointerKind::Move))
        .unwrap();
    assert!(ui.interaction_state().dragging);
    ui.reconcile_children(
        &root,
        vec![
            Element::new("source", DragSourceBox { armed: None }),
            Element::new(
                "target",
                DropTargetBox {
                    drops: Rc::clone(&drops),
                },
            )
            .with_pass_through(false),
        ],
    )
    .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    ui.dispatch_pointer(PointerEvent::new(
        on_target,
        PointerKind::Release(PointerButton::Primary),
    ))
    .unwrap();
    assert_eq!(
        drops.get(),
        1,
        "target restored from pass-through under stationary drag must receive Drop"
    );
}
