//! Read-only `Runtime::press_target` routing queries across menus, submenus,
//! popovers, modal dialogs, cross-window application modals, pointer capture,
//! hidden windows, and error paths.

use pert_ui::{
    component::*,
    host::HostIntegration,
    inspection::{ModalScope, PressTarget},
    prelude::*,
    testing::*,
};
use std::{cell::Cell, rc::Rc, time::Duration};

fn ui() -> Runtime {
    let ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(480.0, 320.0, 1.0).unwrap())
        .unwrap();
    ui
}

fn center(rect: Rect) -> Point {
    Point::new(
        rect.x() + rect.width() / 2.0,
        rect.y() + rect.height() / 2.0,
    )
    .unwrap()
}

#[test]
fn press_target_reports_menu_overlay_outside_dismissal_and_modal_blocking_without_side_effects() {
    let mut ui = ui();
    let dialog = DialogController::new(&ui);
    let menu = Menu::new(
        &ui,
        "Actions",
        vec![
            MenuItem::new("first", "First action", |_| Ok(())),
            MenuItem::new("second", "Second action", |_| Ok(())),
            MenuItem::new("third", "Third action", |_| Ok(())),
        ],
    )
    .unwrap();
    let root = ui
        .mount_tree(Element::new(
            "root",
            Dialog::new(
                dialog.clone(),
                Element::new(
                    "body",
                    Row::new([
                        Element::new(
                            "left",
                            Column::new([
                                Element::new("menu", menu),
                                Element::new("covered", Button::new("Covered button", |_| Ok(()))),
                            ]),
                        ),
                        Element::new("far", Button::new("Far away button", |_| Ok(()))),
                    ])
                    .gap(Length::new(120.0).unwrap())
                    .align(Align::Start),
                ),
                Element::new("ok", Button::new("OK", |_| Ok(()))),
            ),
        ))
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();

    let window = ui.primary_window();
    let covered = ui.find_descendant(&root, "covered").unwrap().unwrap();
    let covered_center = center(ui.bounds(&covered).unwrap().unwrap());
    let far = ui.find_descendant(&root, "far").unwrap().unwrap();
    let far_center = center(ui.bounds(&far).unwrap().unwrap());

    // At rest, querying the button reaches the button without changing inspection.
    let before = ui.inspect();
    assert_eq!(
        ui.press_target(&window, covered_center).unwrap(),
        PressTarget::Component(covered.clone())
    );
    assert_eq!(
        ui.press_target(&window, Point::new(500.0, 350.0).unwrap())
            .unwrap(),
        PressTarget::Nothing
    );
    assert_eq!(ui.inspect(), before);

    // Open the menu directly above `covered`.
    let menu_trigger = ui.find_descendant(&root, "trigger").unwrap().unwrap();
    Driver::new(&mut ui).click(&menu_trigger).unwrap();
    let now = ui.now();
    ui.flush(now).unwrap();

    let before_menu = ui.inspect();
    let hit = ui.press_target(&window, covered_center).unwrap();
    match hit {
        PressTarget::Component(id) => {
            assert_ne!(id, covered, "open menu sits over the covered button");
        }
        other => panic!("expected menu component over covered button, got {other:?}"),
    }
    // A point outside the open menu would dismiss the menu rather than reaching `far`.
    assert!(
        matches!(
            ui.press_target(&window, far_center).unwrap(),
            PressTarget::Dismisses(_)
        ),
        "outside press on an open nonmodal menu reports Dismisses, not the button behind it"
    );
    assert_eq!(
        ui.inspect(),
        before_menu,
        "press_target must leave the inspection snapshot unchanged"
    );

    // Close the menu and open a modal dialog: points behind it report Blocked.
    Driver::new(&mut ui).key(KeyCode::Escape).unwrap();
    dialog.open().unwrap();
    let now = ui.now();
    ui.flush(now).unwrap();

    let before_dialog = ui.inspect();
    assert!(
        matches!(
            ui.press_target(&window, covered_center).unwrap(),
            PressTarget::Blocked {
                scope: ModalScope::Window,
                ..
            }
        ),
        "modal dialog blocks points behind it"
    );
    let ok = ui.find_descendant(&root, "ok").unwrap().unwrap();
    let ok_center = center(ui.bounds(&ok).unwrap().unwrap());
    assert_eq!(
        ui.press_target(&window, ok_center).unwrap(),
        PressTarget::Component(ok)
    );
    assert_eq!(ui.inspect(), before_dialog);
}

#[test]
fn press_target_handles_capture_submenu_fallthrough_cross_window_modal_and_window_errors() {
    // 1. Submenu fallthrough: pressing inside the parent menu while a submenu is
    //    open returns the parent menu component rather than Dismisses.
    let mut ui = ui();
    let menu = Menu::new(
        &ui,
        "File",
        vec![
            MenuItem::submenu(
                "sub",
                "Export",
                vec![MenuItem::new("wav", "WAV", |_| Ok(()))],
            ),
            MenuItem::new("quit", "Quit", |_| Ok(())),
        ],
    )
    .unwrap();
    let root = ui
        .mount_tree(Element::new(
            "col",
            Column::new([Element::new("menu", menu)]),
        ))
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    let trigger = ui.find_descendant(&root, "trigger").unwrap().unwrap();
    Driver::new(&mut ui).click(&trigger).unwrap();
    Driver::new(&mut ui).key(KeyCode::ArrowRight).unwrap();
    let now = ui.now();
    ui.flush(now).unwrap();

    // Find the parent menu panel and submenu panel bounds.
    let panels: Vec<(u64, Rect)> = ui
        .inspect()
        .components
        .into_iter()
        .filter(|c| {
            c.visible
                && c.details
                    .semantics
                    .as_ref()
                    .is_some_and(|s| s.role == SemanticRole::Menu && !s.items.is_empty())
        })
        .filter_map(|c| {
            let [x, y, w, h] = c.details.box_model.border_box?;
            Some((c.id, Rect::new(x, y, w, h).ok()?))
        })
        .collect();
    assert_eq!(panels.len(), 2, "parent menu and submenu are both open");
    let parent_panel = panels
        .iter()
        .min_by(|a, b| a.1.x().total_cmp(&b.1.x()))
        .unwrap();
    let window = ui.primary_window();
    let hit = ui.press_target(&window, center(parent_panel.1)).unwrap();
    assert!(
        matches!(hit, PressTarget::Component(ref id) if ui.inspection_id(id).unwrap() == parent_panel.0),
        "point inside parent menu while submenu is open reaches parent menu: got {hit:?}"
    );

    // 2. Pointer capture overrides spatial hit testing.
    struct Capturer;
    impl Component for Capturer {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
            Ok(Size::from([60, 30]))
        }
        fn pointer_input(
            &mut self,
            cx: &mut EventContext,
            event: PointerEvent,
        ) -> Result<InputOutcome, RuntimeError> {
            if matches!(event.kind(), PointerKind::Press(PointerButton::Primary)) {
                cx.capture_pointer()?;
                return Ok(InputOutcome::Handled);
            }
            Ok(InputOutcome::Ignored)
        }
    }
    let mut cap_ui = self::ui();
    let cap_root = cap_ui
        .mount_tree(Element::new(
            "col",
            Column::new([
                Element::new("cap", Capturer),
                Element::new("other", Button::new("Other", |_| Ok(()))),
            ]),
        ))
        .unwrap();
    cap_ui.flush(Duration::ZERO).unwrap();
    let cap_id = cap_ui.find(&cap_root, &["cap"]).unwrap().unwrap();
    let other_id = cap_ui.find(&cap_root, &["other"]).unwrap().unwrap();
    let cap_pt = center(cap_ui.bounds(&cap_id).unwrap().unwrap());
    let other_pt = center(cap_ui.bounds(&other_id).unwrap().unwrap());
    cap_ui
        .pointer_input(PointerEvent::new(
            cap_pt,
            PointerKind::Press(PointerButton::Primary),
        ))
        .unwrap();
    let cap_win = cap_ui.primary_window();
    assert_eq!(
        cap_ui.press_target(&cap_win, other_pt).unwrap(),
        PressTarget::Captured(cap_id)
    );

    // 3. Cross-window ApplicationDialog blocks another parked window, and
    //    ForeignRuntime / Hidden / Unmounted window errors are typed.
    let mut mw_ui = self::ui();
    let app_dialog = DialogController::new(&mw_ui);
    let mw_root = mw_ui
        .mount_tree(Element::new(
            "root",
            Dialog::new(
                app_dialog.clone(),
                Element::new(
                    "col",
                    Column::new([
                        Element::new("primary-btn", Button::new("Primary", |_| Ok(()))),
                        Element::new("detached", Button::new("Detached", |_| Ok(()))),
                    ]),
                ),
                Element::new("close", Button::new("Close", |_| Ok(()))),
            )
            .application_modal(),
        ))
        .unwrap();
    mw_ui.flush(Duration::ZERO).unwrap();
    let primary = mw_ui.primary_window();
    let detached_view = mw_ui
        .find_descendant(&mw_root, "detached")
        .unwrap()
        .unwrap();
    let prepared = mw_ui
        .prepare_detach(&detached_view, NativeWindowOptions::new("Second").unwrap())
        .unwrap();
    let second = mw_ui.commit_detach(prepared).unwrap();
    mw_ui.select_window(&second).unwrap();
    mw_ui
        .set_viewport(Viewport::new(240.0, 120.0, 1.0).unwrap())
        .unwrap();
    mw_ui.flush(Duration::ZERO).unwrap();
    let det_center = center(mw_ui.bounds(&detached_view).unwrap().unwrap());

    // Query parked primary window while `second` is selected (no select_window side effect).
    let primary_btn = mw_ui
        .find_descendant(&mw_root, "primary-btn")
        .unwrap()
        .unwrap();
    let primary_center = center(mw_ui.bounds(&primary_btn).unwrap().unwrap());
    assert_eq!(
        mw_ui.press_target(&primary, primary_center).unwrap(),
        PressTarget::Component(primary_btn)
    );
    assert_eq!(mw_ui.current_window(), second);

    // Open application modal in primary window -> blocks parked/active `second` window.
    mw_ui.select_window(&primary).unwrap();
    app_dialog.open().unwrap();
    mw_ui.flush(Duration::ZERO).unwrap();
    assert!(matches!(
        mw_ui.press_target(&second, det_center).unwrap(),
        PressTarget::Blocked {
            scope: ModalScope::Application,
            ..
        }
    ));

    // ForeignRuntime, Hidden, and Unmounted window errors.
    let outsider = self::ui();
    assert_eq!(
        mw_ui.press_target(&outsider.primary_window(), Point::ZERO),
        Err(RuntimeError::ForeignRuntime)
    );
    app_dialog.cancel().unwrap();
    mw_ui.flush(Duration::ZERO).unwrap();
    mw_ui.select_window(&second).unwrap();
    mw_ui.set_window_visible(false).unwrap();
    assert_eq!(
        mw_ui.press_target(&second, det_center),
        Err(RuntimeError::Hidden)
    );
    mw_ui.set_window_visible(true).unwrap();
    mw_ui.redock(&second).unwrap();
    assert_eq!(
        mw_ui.press_target(&second, det_center),
        Err(RuntimeError::Unmounted)
    );
}

#[test]
fn press_target_covers_view_modal_scrim_quick_pick_popover_drag_stale_detach_and_shutdown() {
    // 1. ViewDialog scrim blocks real pointer_input (press & wheel) from
    //    falling through to an ancestor container, keeps pointer_hits_ui true,
    //    reports Blocked(View) on the scrim, and leaves sibling views clickable.
    struct AncestorSpy {
        child: Option<Element>,
        presses: Rc<Cell<usize>>,
        wheels: Rc<Cell<usize>>,
    }
    impl Component for AncestorSpy {
        fn take_children(&mut self) -> Vec<Element> {
            self.child.take().into_iter().collect()
        }
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn measure(&self, cx: &MeasureContext<'_>, a: Constraints) -> Result<Size, RuntimeError> {
            cx.measure(0, a)
        }
        fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
            cx.place(0, Rect::from_size(size))
        }
        fn pointer_input(
            &mut self,
            _: &mut EventContext,
            event: PointerEvent,
        ) -> Result<InputOutcome, RuntimeError> {
            match event.kind() {
                PointerKind::Press(_) => {
                    self.presses.set(self.presses.get() + 1);
                    Ok(InputOutcome::Handled)
                }
                PointerKind::Scroll(_) => {
                    self.wheels.set(self.wheels.get() + 1);
                    Ok(InputOutcome::Handled)
                }
                _ => Ok(InputOutcome::Ignored),
            }
        }
    }

    let mut ui = self::ui();
    let presses = Rc::new(Cell::new(0usize));
    let wheels = Rc::new(Cell::new(0usize));
    let view_dialog = DialogController::new(&ui);
    let sibling_clicks = Rc::new(Cell::new(0usize));
    let sibling_cb = sibling_clicks.clone();
    let root = ui
        .mount_tree(Element::new(
            "spy",
            AncestorSpy {
                presses: presses.clone(),
                wheels: wheels.clone(),
                child: Some(Element::new(
                    "row",
                    Row::new([
                        Element::new(
                            "view-dialog",
                            Dialog::new(
                                view_dialog.clone(),
                                Element::new(
                                    "pane",
                                    Container::new(Element::new(
                                        "under",
                                        Button::new("Under", |_| Ok(())),
                                    ))
                                    .padding(Length::new(100.0).unwrap()),
                                ),
                                Element::new("ok", Button::new("OK", |_| Ok(()))),
                            )
                            .view_modal(),
                        ),
                        Element::new(
                            "sibling",
                            Button::new("Sibling", move |_| {
                                sibling_cb.set(sibling_cb.get() + 1);
                                Ok(())
                            }),
                        ),
                    ])
                    .align(Align::Start),
                )),
            },
        ))
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    view_dialog.open().unwrap();
    ui.flush(Duration::ZERO).unwrap();

    let window = ui.primary_window();
    let dlg_owner = ui.find_descendant(&root, "view-dialog").unwrap().unwrap();
    let dlg_bounds = ui.bounds(&dlg_owner).unwrap().unwrap();
    let scrim_pt = Point::new(dlg_bounds.x() + 4.0, dlg_bounds.y() + 4.0).unwrap();
    assert!(
        ui.pointer_hits_ui(scrim_pt),
        "view-modal scrim still counts as UI space for embedded hosts"
    );
    assert!(matches!(
        ui.press_target(&window, scrim_pt).unwrap(),
        PressTarget::Blocked {
            scope: ModalScope::View,
            ..
        }
    ));
    let outcome = ui
        .pointer_input(PointerEvent::new(
            scrim_pt,
            PointerKind::Press(PointerButton::Primary),
        ))
        .unwrap();
    assert_eq!(outcome, InputOutcome::Handled);
    ui.pointer_input(PointerEvent::new(
        scrim_pt,
        PointerKind::Scroll(Point::new(0.0, 24.0).unwrap()),
    ))
    .unwrap();
    assert_eq!(
        presses.get(),
        0,
        "scrim press must not fall through to ancestor"
    );
    assert_eq!(
        wheels.get(),
        0,
        "scrim wheel must not fall through to ancestor"
    );

    // Sibling outside the ViewDialog's owner remains clickable.
    let sibling = ui.find_descendant(&root, "sibling").unwrap().unwrap();
    let sibling_pt = center(ui.bounds(&sibling).unwrap().unwrap());
    assert_eq!(
        ui.press_target(&window, sibling_pt).unwrap(),
        PressTarget::Component(sibling.clone())
    );
    Driver::new(&mut ui).click(&sibling).unwrap();
    assert_eq!(sibling_clicks.get(), 1);

    // 2. Modal QuickPick backdrop reports Dismisses (matching its close-on-click
    //    behavior) while its frame reports Component.
    let mut qp_ui = self::ui();
    let picker = QuickPickController::new(&qp_ui);
    qp_ui
        .mount_tree(Element::new(
            "qp",
            QuickPick::new(
                picker.clone(),
                Element::new("bg", Button::new("Background", |_| Ok(()))),
                |_, _| Ok(PickChoice::Done),
            ),
        ))
        .unwrap();
    qp_ui.flush(Duration::ZERO).unwrap();
    picker.open(vec![PickItem::new("a", "Alpha")]).unwrap();
    qp_ui.flush(Duration::ZERO).unwrap();
    let qp_win = qp_ui.primary_window();
    let backdrop_pt = Point::new(4.0, 4.0).unwrap();
    assert!(qp_ui.pointer_hits_ui(backdrop_pt));
    assert!(matches!(
        qp_ui.press_target(&qp_win, backdrop_pt).unwrap(),
        PressTarget::Dismisses(_)
    ));
    let query_field = qp_ui.focused().expect("quick pick focuses search field");
    let query_pt = center(qp_ui.bounds(&query_field).unwrap().unwrap());
    assert!(matches!(
        qp_ui.press_target(&qp_win, query_pt).unwrap(),
        PressTarget::Component(_)
    ));

    // 3. Popover outside press reports Dismisses.
    let mut pop_ui = self::ui();
    let pop_open = pop_ui.signal(true);
    let pop_root = pop_ui
        .mount_tree(Element::new(
            "row",
            Row::new([
                Element::new(
                    "pop",
                    Popover::new(
                        pop_open.clone(),
                        Element::new("anchor", Button::new("Open", |_| Ok(()))),
                        Element::new("inside", Button::new("Inside", |_| Ok(()))),
                    ),
                ),
                Element::new("outside", Button::new("Outside", |_| Ok(()))),
            ])
            .gap(Length::new(140.0).unwrap())
            .align(Align::Start),
        ))
        .unwrap();
    pop_ui.flush(Duration::ZERO).unwrap();
    let pop_win = pop_ui.primary_window();
    let outside = pop_ui
        .find_descendant(&pop_root, "outside")
        .unwrap()
        .unwrap();
    let outside_pt = center(pop_ui.bounds(&outside).unwrap().unwrap());
    assert!(matches!(
        pop_ui.press_target(&pop_win, outside_pt).unwrap(),
        PressTarget::Dismisses(_)
    ));

    // 4. Active drag reports PressTarget::Drag(source).
    struct Dragger;
    impl Component for Dragger {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
            Ok(Size::from([60, 30]))
        }
        fn pointer_input(
            &mut self,
            cx: &mut EventContext,
            event: PointerEvent,
        ) -> Result<InputOutcome, RuntimeError> {
            if matches!(event.kind(), PointerKind::Press(PointerButton::Primary)) {
                cx.start_drag(
                    DragPayload::new(()),
                    DropOperations::MOVE,
                    DragPreview::none(),
                )?;
                return Ok(InputOutcome::Handled);
            }
            Ok(InputOutcome::Ignored)
        }
    }
    let mut drag_ui = self::ui();
    let drag_root = drag_ui
        .mount_tree(Element::new(
            "col",
            Column::new([
                Element::new("src", Dragger),
                Element::new("other", Button::new("Other", |_| Ok(()))),
            ]),
        ))
        .unwrap();
    drag_ui.flush(Duration::ZERO).unwrap();
    let src = drag_ui.find(&drag_root, &["src"]).unwrap().unwrap();
    let other = drag_ui.find(&drag_root, &["other"]).unwrap().unwrap();
    let src_pt = center(drag_ui.bounds(&src).unwrap().unwrap());
    let other_pt = center(drag_ui.bounds(&other).unwrap().unwrap());
    drag_ui
        .pointer_input(PointerEvent::new(
            src_pt,
            PointerKind::Press(PointerButton::Primary),
        ))
        .unwrap();
    let drag_win = drag_ui.primary_window();
    assert_eq!(
        drag_ui.press_target(&drag_win, other_pt).unwrap(),
        PressTarget::Drag(src)
    );

    // 5. Between commit_detach and the destination's first flush, stale
    //    source-window geometry is NOT returned in the destination window.
    let mut det_ui = self::ui();
    let det_root = det_ui
        .mount_tree(Element::new(
            "col",
            Column::new([
                Element::new("top", Button::new("Top", |_| Ok(()))),
                Element::new("move-me", Button::new("Moved", |_| Ok(()))),
            ]),
        ))
        .unwrap();
    det_ui.flush(Duration::ZERO).unwrap();
    let moved = det_ui.find(&det_root, &["move-me"]).unwrap().unwrap();
    let old_pt = center(det_ui.bounds(&moved).unwrap().unwrap());
    let prepared = det_ui
        .prepare_detach(&moved, NativeWindowOptions::new("Second").unwrap())
        .unwrap();
    let second = det_ui.commit_detach(prepared).unwrap();
    assert_eq!(
        det_ui.press_target(&second, old_pt).unwrap(),
        PressTarget::Nothing,
        "unflushed detached window must not match stale source-window coordinates"
    );

    // 6. After shutdown, press_target returns RuntimeError::Closed.
    let win = det_ui.primary_window();
    det_ui.shutdown();
    assert_eq!(
        det_ui.press_target(&win, Point::ZERO),
        Err(RuntimeError::Closed)
    );
}
