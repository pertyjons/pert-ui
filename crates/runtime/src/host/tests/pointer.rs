//! What the interface takes of the pointer.

use super::*;

#[test]
fn pass_through_and_dispatch_pointer_arbitrate_panels_and_host_drags() {
    let mut ui = runtime_with_viewport();
    let panel_rect = Rect::new(10.0, 10.0, 40.0, 30.0).unwrap();
    let fg_rect = Rect::new(90.0, 10.0, 20.0, 20.0).unwrap();
    let hovered = Rc::new(Cell::new(false));
    let measures = Rc::new(Cell::new(0));
    ui.mount_tree(
        Element::new(
            "hud",
            FixedPlacementHost::new(
                vec![
                    ("panel", panel_rect),
                    ("fg", Rect::new(0.0, 0.0, 120.0, 80.0).unwrap()),
                ],
                vec![
                    Element::new("panel", AccentBox),
                    Element::new(
                        "fg",
                        HoverTracker {
                            hovered: hovered.clone(),
                            measures: measures.clone(),
                            foreground_hit: Some(fg_rect),
                        },
                    )
                    .with_pass_through(true),
                ],
            ),
        )
        .with_pass_through(true),
    )
    .unwrap();
    ui.flush(Duration::ZERO).unwrap();

    let empty = Point::new(70.0, 60.0).unwrap();
    let on_panel = Point::new(20.0, 20.0).unwrap();
    let on_fg = Point::new(95.0, 15.0).unwrap();

    assert!(!ui.pointer_hits_ui(empty));
    assert!(ui.pointer_hits_ui(on_panel));
    // Foreground hit testing remains active even on a pass-through element.
    assert!(ui.pointer_hits_ui(on_fg));

    // Press in empty pass-through space, drag across panel, release on panel: host keeps entire gesture.
    let host_press = ui
        .dispatch_pointer(PointerEvent::new(
            empty,
            PointerKind::Press(PointerButton::Primary),
        ))
        .unwrap();
    assert_eq!(host_press.outcome, InputOutcome::Ignored);
    assert!(!host_press.claimed_by_ui);
    assert!(!ui.interaction_state().pointer_buttons_claimed);

    let host_drag = ui
        .dispatch_pointer(PointerEvent::new(on_panel, PointerKind::Move))
        .unwrap();
    assert!(!host_drag.claimed_by_ui);

    let host_release = ui
        .dispatch_pointer(PointerEvent::new(
            on_panel,
            PointerKind::Release(PointerButton::Primary),
        ))
        .unwrap();
    assert!(!host_release.claimed_by_ui);

    // Press on plain panel (returns Ignored), drag off into empty space, release in empty space: UI claims all.
    let ui_press = ui
        .dispatch_pointer(PointerEvent::new(
            on_panel,
            PointerKind::Press(PointerButton::Primary),
        ))
        .unwrap();
    assert_eq!(ui_press.outcome, InputOutcome::Ignored);
    assert!(ui_press.claimed_by_ui);
    assert!(ui.interaction_state().pointer_buttons_claimed);

    let ui_drag = ui
        .dispatch_pointer(PointerEvent::new(empty, PointerKind::Move))
        .unwrap();
    assert!(ui_drag.claimed_by_ui);

    let ui_release = ui
        .dispatch_pointer(PointerEvent::new(
            empty,
            PointerKind::Release(PointerButton::Primary),
        ))
        .unwrap();
    assert!(ui_release.claimed_by_ui);
    assert!(!ui.interaction_state().pointer_buttons_claimed);

    // Scroll over panel is claimed; scroll over empty space is not.
    let scroll_panel = ui
        .dispatch_pointer(PointerEvent::new(
            on_panel,
            PointerKind::Scroll(Point::new(0.0, 10.0).unwrap()),
        ))
        .unwrap();
    assert!(scroll_panel.claimed_by_ui);
    let scroll_empty = ui
        .dispatch_pointer(PointerEvent::new(
            empty,
            PointerKind::Scroll(Point::new(0.0, 10.0).unwrap()),
        ))
        .unwrap();
    assert!(!scroll_empty.claimed_by_ui);

    // cancel_input clears claimed buttons.
    let _ = ui
        .dispatch_pointer(PointerEvent::new(
            on_panel,
            PointerKind::Press(PointerButton::Secondary),
        ))
        .unwrap();
    assert!(ui.interaction_state().pointer_buttons_claimed);
    ui.cancel_input().unwrap();
    assert!(!ui.interaction_state().pointer_buttons_claimed);
}

#[test]
fn pass_through_redescription_refreshes_stationary_hover_without_layout() {
    let mut ui = runtime_with_viewport();
    let hovered = Rc::new(Cell::new(false));
    let measures = Rc::new(Cell::new(0));
    let box_rect = Rect::new(10.0, 10.0, 50.0, 40.0).unwrap();
    let root = ui
        .mount_tree(
            Element::new(
                "root",
                FixedPlacementHost::new(
                    vec![("item", box_rect)],
                    vec![Element::new(
                        "item",
                        HoverTracker {
                            hovered: hovered.clone(),
                            measures: measures.clone(),
                            foreground_hit: None,
                        },
                    )],
                ),
            )
            .with_pass_through(true),
        )
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();

    let inside = Point::new(25.0, 25.0).unwrap();
    let _ = ui
        .dispatch_pointer(PointerEvent::new(inside, PointerKind::Move))
        .unwrap();
    assert!(hovered.get());
    let before_measures = measures.get();

    // Turning pass_through on refreshes stationary hover without re-measuring.
    ui.reconcile_children(
        &root,
        vec![
            Element::new(
                "item",
                HoverTracker {
                    hovered: hovered.clone(),
                    measures: measures.clone(),
                    foreground_hit: None,
                },
            )
            .with_pass_through(true),
        ],
    )
    .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    assert!(!hovered.get());
    assert!(!ui.pointer_hits_ui(inside));
    assert_eq!(measures.get(), before_measures);

    // Turning pass_through back off restores hover at the stationary pointer.
    ui.reconcile_children(
        &root,
        vec![Element::new(
            "item",
            HoverTracker {
                hovered: hovered.clone(),
                measures: measures.clone(),
                foreground_hit: None,
            },
        )],
    )
    .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    assert!(hovered.get());
    assert!(ui.pointer_hits_ui(inside));
    assert_eq!(measures.get(), before_measures);
}

#[test]
fn popover_outside_press_dismissal_and_matching_release_are_claimed_by_ui() {
    let mut ui = runtime_with_viewport();
    let open = ui.signal(true);
    let dismissed = Rc::new(Cell::new(0));
    let anchor_rect = Rect::new(10.0, 10.0, 30.0, 20.0).unwrap();
    ui.mount_tree(
        Element::new(
            "hud",
            FixedPlacementHost::new(
                vec![("owner", anchor_rect)],
                vec![Element::new(
                    "owner",
                    SurfaceOwner {
                        open: open.clone(),
                        is_open: true,
                        kind: SurfaceKind::Popover,
                        dismissed: dismissed.clone(),
                        popup: RefCell::new(Some(Element::new(
                            "popup",
                            FixedSizeBox(Size::new(40.0, 30.0).unwrap()),
                        ))),
                    },
                )],
            ),
        )
        .with_pass_through(true),
    )
    .unwrap();
    ui.flush(Duration::ZERO).unwrap();

    // Outside the popover and anchor, in empty pass-through space.
    let outside = Point::new(110.0, 70.0).unwrap();
    assert!(!ui.pointer_hits_ui(outside));

    let press = ui
        .dispatch_pointer(PointerEvent::new(
            outside,
            PointerKind::Press(PointerButton::Primary),
        ))
        .unwrap();
    assert_eq!(press.outcome, InputOutcome::Handled);
    assert!(press.claimed_by_ui);
    assert_eq!(dismissed.get(), 1);
    assert!(ui.interaction_state().pointer_buttons_claimed);

    // The matching release is also claimed by the UI even though the popup is gone.
    let release = ui
        .dispatch_pointer(PointerEvent::new(
            outside,
            PointerKind::Release(PointerButton::Primary),
        ))
        .unwrap();
    assert_eq!(release.outcome, InputOutcome::Handled);
    assert!(release.claimed_by_ui);
    assert!(!ui.interaction_state().pointer_buttons_claimed);
}

#[test]
fn captured_pointer_final_release_stays_claimed_by_ui() {
    let mut ui = runtime_with_viewport();
    let releases = Rc::new(Cell::new(0));
    let rect = Rect::new(10.0, 10.0, 30.0, 20.0).unwrap();
    ui.mount_tree(
        Element::new(
            "hud",
            FixedPlacementHost::new(
                vec![("btn", rect)],
                vec![Element::new(
                    "btn",
                    CapturingControl {
                        releases: releases.clone(),
                    },
                )],
            ),
        )
        .with_pass_through(true),
    )
    .unwrap();
    ui.flush(Duration::ZERO).unwrap();

    let press = ui
        .dispatch_pointer(PointerEvent::new(
            Point::new(20.0, 15.0).unwrap(),
            PointerKind::Press(PointerButton::Primary),
        ))
        .unwrap();
    assert!(press.claimed_by_ui);
    assert!(ui.interaction_state().pointer_captured);

    let release = ui
        .dispatch_pointer(PointerEvent::new(
            Point::new(100.0, 70.0).unwrap(),
            PointerKind::Release(PointerButton::Primary),
        ))
        .unwrap();
    assert_eq!(releases.get(), 1);
    assert!(release.claimed_by_ui);
    assert!(!ui.interaction_state().pointer_captured);
    assert!(!ui.interaction_state().pointer_buttons_claimed);
}

#[test]
fn modal_scopes_arbitrate_view_window_and_cross_window_application_modals() {
    // View-modal blocks only inside its owning view.
    let mut ui = runtime_with_viewport();
    let open = ui.signal(true);
    let view_rect = Rect::new(0.0, 0.0, 60.0, 80.0).unwrap();
    ui.mount_tree(
        Element::new(
            "hud",
            FixedPlacementHost::new(
                vec![("view", view_rect)],
                vec![Element::new(
                    "view",
                    SurfaceOwner {
                        open: open.clone(),
                        is_open: true,
                        kind: SurfaceKind::ViewDialog,
                        dismissed: Rc::new(Cell::new(0)),
                        popup: RefCell::new(Some(Element::new(
                            "dialog",
                            FixedSizeBox(Size::new(20.0, 20.0).unwrap()),
                        ))),
                    },
                )],
            ),
        )
        .with_pass_through(true),
    )
    .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    assert_eq!(ui.interaction_state().modal_scope, ModalScope::View);

    // Inside owning view (outside dialog): blocked by view modal.
    let inside_view = Point::new(5.0, 5.0).unwrap();
    let scroll_in_view = ui
        .dispatch_pointer(PointerEvent::new(
            inside_view,
            PointerKind::Scroll(Point::new(0.0, 5.0).unwrap()),
        ))
        .unwrap();
    assert!(scroll_in_view.claimed_by_ui);

    // Outside owning view in pass-through HUD area: free for the host.
    let outside_view = Point::new(100.0, 40.0).unwrap();
    let press_outside = ui
        .dispatch_pointer(PointerEvent::new(
            outside_view,
            PointerKind::Press(PointerButton::Primary),
        ))
        .unwrap();
    assert!(!press_outside.claimed_by_ui);
    let _ = ui
        .dispatch_pointer(PointerEvent::new(
            outside_view,
            PointerKind::Release(PointerButton::Primary),
        ))
        .unwrap();

    // Window-modal (`SurfaceKind::Dialog`) blocks the entire window including pass-through space.
    let mut win_ui = runtime_with_viewport();
    let win_open = win_ui.signal(true);
    win_ui
        .mount_tree(
            Element::new(
                "root",
                FixedPlacementHost::new(
                    vec![("owner", Rect::new(0.0, 0.0, 60.0, 80.0).unwrap())],
                    vec![Element::new(
                        "owner",
                        SurfaceOwner {
                            open: win_open,
                            is_open: true,
                            kind: SurfaceKind::Dialog,
                            dismissed: Rc::new(Cell::new(0)),
                            popup: RefCell::new(Some(Element::new(
                                "dialog",
                                FixedSizeBox(Size::new(20.0, 20.0).unwrap()),
                            ))),
                        },
                    )],
                ),
            )
            .with_pass_through(true),
        )
        .unwrap();
    win_ui.flush(Duration::ZERO).unwrap();
    assert_eq!(win_ui.interaction_state().modal_scope, ModalScope::Window);
    let win_press = win_ui
        .dispatch_pointer(PointerEvent::new(
            outside_view,
            PointerKind::Press(PointerButton::Primary),
        ))
        .unwrap();
    assert!(win_press.claimed_by_ui);
    let win_release = win_ui
        .dispatch_pointer(PointerEvent::new(
            outside_view,
            PointerKind::Release(PointerButton::Primary),
        ))
        .unwrap();
    assert!(win_release.claimed_by_ui);

    // Application-modal on another native window blocks the selected window too.
    let mut app_ui = runtime_with_viewport();
    let app_open = app_ui.signal(true);
    let other_view = app_ui
        .mount_tree(
            Element::new(
                "root",
                FixedPlacementHost::new(
                    vec![
                        ("modal_owner", Rect::new(0.0, 0.0, 60.0, 80.0).unwrap()),
                        ("detachable", Rect::new(60.0, 0.0, 60.0, 80.0).unwrap()),
                    ],
                    vec![
                        Element::new(
                            "modal_owner",
                            SurfaceOwner {
                                open: app_open.clone(),
                                is_open: false,
                                kind: SurfaceKind::ApplicationDialog,
                                dismissed: Rc::new(Cell::new(0)),
                                popup: RefCell::new(Some(Element::new(
                                    "app_dialog",
                                    FixedSizeBox(Size::new(30.0, 20.0).unwrap()),
                                ))),
                            },
                        ),
                        Element::new("detachable", AccentBox).with_pass_through(true),
                    ],
                ),
            )
            .with_pass_through(true),
        )
        .unwrap();
    // Detach the sibling before opening the application modal.
    app_open.set(false).unwrap();
    app_ui.flush(Duration::ZERO).unwrap();
    let detachable = app_ui
        .children(&other_view)
        .unwrap()
        .into_iter()
        .nth(1)
        .unwrap();
    let prepared = app_ui
        .prepare_detach(&detachable, NativeWindowOptions::new("Second").unwrap())
        .unwrap();
    let second = app_ui.commit_detach(prepared).unwrap();
    app_ui.flush(Duration::ZERO).unwrap();

    // Open application modal on main window, then test input on second window.
    let main = app_ui.window_of(&other_view).unwrap();
    app_ui.select_window(&main).unwrap();
    app_open.set(true).unwrap();
    app_ui.flush(Duration::ZERO).unwrap();
    assert_eq!(
        app_ui.interaction_state().modal_scope,
        ModalScope::Application
    );

    app_ui.select_window(&second).unwrap();
    assert_eq!(
        app_ui.interaction_state().modal_scope,
        ModalScope::Application
    );
    let blocked_press = app_ui
        .dispatch_pointer(PointerEvent::new(
            Point::new(10.0, 10.0).unwrap(),
            PointerKind::Press(PointerButton::Primary),
        ))
        .unwrap();
    assert!(blocked_press.claimed_by_ui);
    let blocked_release = app_ui
        .dispatch_pointer(PointerEvent::new(
            Point::new(10.0, 10.0).unwrap(),
            PointerKind::Release(PointerButton::Primary),
        ))
        .unwrap();
    assert!(blocked_release.claimed_by_ui);
}
