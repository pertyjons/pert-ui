use crate::{
    CaptureRequest, CaptureTarget, Color, ColorRole, Component, DrawCommand, DrawError, Element,
    FontSource, NativeWindowOptions, Painter, PhysicalExtent, Rect, Runtime, RuntimeError,
    ThemeMode, UpdateContext, Viewport, host::HostIntegration,
};
use std::time::Duration;

struct ThemeBackgroundBox;
impl Component for ThemeBackgroundBox {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        let color = painter.color(ColorRole::Background);
        painter.fill_rect(Rect::from_size(painter.size()), color);
        Ok(())
    }
}

struct AccentBox;
impl Component for AccentBox {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        painter.fill_rect(Rect::from_size(painter.size()), Color::ACCENT);
        Ok(())
    }
}

fn runtime_with_viewport() -> Runtime {
    let ui = Runtime::with_fonts(FontSource::none());
    ui.set_viewport(Viewport::from_physical(PhysicalExtent::new(120, 80), 1.0).unwrap())
        .unwrap();
    ui
}

#[test]
fn scene_background_defaults_to_theme_and_overrides_without_mutating_palette() {
    let mut ui = runtime_with_viewport();
    ui.mount_tree(Element::new("box", ThemeBackgroundBox))
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();

    assert_eq!(ui.scene_background(), None);
    let theme_bg = ui
        .theme()
        .palette(ThemeMode::Dark)
        .unwrap()
        .color(ColorRole::Background);
    let baseline = ui.paint().unwrap();
    assert_eq!(baseline.background(), theme_bg);
    assert!(!ui.needs_paint());

    // Setting the same None override leaves the scene clean.
    ui.set_scene_background(None).unwrap();
    assert!(!ui.needs_paint());

    // Pinning to the current theme background does not spuriously dirty the scene.
    ui.set_scene_background(Some(theme_bg)).unwrap();
    assert_eq!(ui.scene_background(), Some(theme_bg));
    assert!(!ui.needs_paint());

    // Overriding to transparent dirties the scene and preserves the palette for widgets.
    let transparent = Color::from_linear(0.0, 0.0, 0.0, 0.0).unwrap();
    ui.set_scene_background(Some(transparent)).unwrap();
    assert!(ui.needs_paint());
    let scene = ui.paint().unwrap();
    assert_eq!(scene.background(), transparent);
    assert_eq!(
        scene.commands(),
        &[DrawCommand::FillRect {
            rect: Rect::new(0.0, 0.0, 120.0, 80.0).unwrap(),
            color: theme_bg,
        }]
    );
    assert!(!ui.needs_paint());

    // Setting the same override again does not dirty the scene.
    ui.set_scene_background(Some(transparent)).unwrap();
    assert!(!ui.needs_paint());

    // Switching themes while overridden still invalidates widgets subscribed to
    // ColorRole::Background while keeping the composed scene background transparent.
    ui.theme().set_mode(ThemeMode::Light).unwrap();
    let light_bg = ui
        .theme()
        .palette(ThemeMode::Light)
        .unwrap()
        .color(ColorRole::Background);
    assert_ne!(light_bg, theme_bg);
    assert!(ui.needs_paint());
    ui.flush(Duration::ZERO).unwrap();
    let light_with_override = ui.paint().unwrap();
    assert_eq!(light_with_override.background(), transparent);
    assert_eq!(
        light_with_override.commands(),
        &[DrawCommand::FillRect {
            rect: Rect::new(0.0, 0.0, 120.0, 80.0).unwrap(),
            color: light_bg,
        }]
    );
    assert!(!ui.needs_paint());

    // Resetting to None restores the active (now light) theme background.
    ui.set_scene_background(None).unwrap();
    assert!(ui.needs_paint());
    assert_eq!(ui.paint().unwrap().background(), light_bg);

    // Subsequent theme changes continue to update the unoverridden scene background.
    ui.theme().set_mode(ThemeMode::Dark).unwrap();
    ui.flush(Duration::ZERO).unwrap();
    assert_eq!(ui.paint().unwrap().background(), theme_bg);
}

#[test]
fn theme_background_change_dirties_only_non_overridden_windows() {
    let mut ui = runtime_with_viewport();
    let view = ui.mount_tree(Element::new("view", AccentBox)).unwrap();
    let main_window = ui.current_window();
    ui.flush(Duration::ZERO).unwrap();

    let prepared = ui
        .prepare_detach(&view, NativeWindowOptions::new("DefaultBg").unwrap())
        .unwrap();
    let detached = ui.commit_detach(prepared).unwrap();
    ui.flush(Duration::ZERO).unwrap();
    let _ = ui.paint().unwrap();
    assert!(!ui.needs_paint());

    // Main window is now empty and gets a transparent override; detached keeps None.
    ui.select_window(&main_window).unwrap();
    ui.flush(Duration::ZERO).unwrap();
    let transparent = Color::from_linear(0.0, 0.0, 0.0, 0.0).unwrap();
    ui.set_scene_background(Some(transparent)).unwrap();
    assert_eq!(ui.paint().unwrap().background(), transparent);
    assert!(!ui.needs_paint());

    // Theme mode change dirties the default window, not the overridden empty window.
    ui.theme().set_mode(ThemeMode::Light).unwrap();
    assert!(!ui.needs_paint());
    assert_eq!(ui.paint().unwrap().background(), transparent);

    ui.select_window(&detached).unwrap();
    assert!(ui.needs_paint());
    let light_bg = ui
        .theme()
        .palette(ThemeMode::Light)
        .unwrap()
        .color(ColorRole::Background);
    assert_eq!(ui.paint().unwrap().background(), light_bg);
}

#[test]
fn capture_scene_inherits_scene_background_override() {
    let mut ui = runtime_with_viewport();
    ui.set_capture_support(true);
    ui.mount_tree(Element::new("box", AccentBox)).unwrap();
    ui.flush(Duration::ZERO).unwrap();

    let transparent = Color::from_linear(0.0, 0.0, 0.0, 0.0).unwrap();
    ui.set_scene_background(Some(transparent)).unwrap();
    let _ = ui.paint().unwrap();

    let window = ui.current_window();
    let _handle = ui.request_capture(CaptureRequest::new(CaptureTarget::window(&window)));
    let jobs = ui.pending_captures();
    assert_eq!(jobs.len(), 1);
    let captured = ui.capture_scene(&jobs[0]).unwrap();
    assert_eq!(captured.background(), transparent);
}

#[test]
fn scene_background_is_per_window_across_detach_and_redock() {
    let mut ui = runtime_with_viewport();
    let view = ui.mount_tree(Element::new("view", AccentBox)).unwrap();
    let main_window = ui.current_window();
    ui.flush(Duration::ZERO).unwrap();

    let transparent = Color::from_linear(0.0, 0.0, 0.0, 0.0).unwrap();
    ui.set_scene_background(Some(transparent)).unwrap();
    assert_eq!(ui.paint().unwrap().background(), transparent);

    // A newly detached window starts with `None` (theme background).
    let prepared = ui
        .prepare_detach(&view, NativeWindowOptions::new("Detached").unwrap())
        .unwrap();
    let detached = ui.commit_detach(prepared).unwrap();
    assert_eq!(ui.scene_background(), None);
    let theme_bg = ui
        .theme()
        .palette(ThemeMode::Dark)
        .unwrap()
        .color(ColorRole::Background);
    ui.flush(Duration::ZERO).unwrap();
    assert_eq!(ui.paint().unwrap().background(), theme_bg);

    // Main window kept its override independently.
    ui.select_window(&main_window).unwrap();
    assert_eq!(ui.scene_background(), Some(transparent));

    // Redocking preserves the destination window's override and composed scene background.
    ui.select_window(&detached).unwrap();
    ui.set_scene_background(Some(Color::ACCENT)).unwrap();
    ui.redock(&detached).unwrap();
    assert_eq!(ui.current_window(), main_window);
    assert_eq!(ui.scene_background(), Some(transparent));
    ui.flush(Duration::ZERO).unwrap();
    assert_eq!(ui.paint().unwrap().background(), transparent);
}

#[test]
fn scene_background_enforces_runtime_phase_errors() {
    let mut ui = runtime_with_viewport();
    let transparent = Color::from_linear(0.0, 0.0, 0.0, 0.0).unwrap();
    ui.set_scene_background(Some(transparent)).unwrap();

    crate::runtime::clipboard_tests::for_each_write_phase(&mut ui, |ui, error| {
        // Refused for both a changed value and an unchanged value.
        assert_eq!(
            ui.set_scene_background(Some(Color::ACCENT)),
            Err(error.clone())
        );
        assert_eq!(ui.set_scene_background(Some(transparent)), Err(error));
        // Stored override remains intact after refusal.
        assert_eq!(ui.scene_background(), Some(transparent));
    });

    ui.shutdown();
    assert_eq!(
        ui.set_scene_background(Some(Color::ACCENT)),
        Err(RuntimeError::Closed)
    );
    assert_eq!(ui.scene_background(), Some(transparent));
    let _ = ui.take_shutdown_errors();
}

use crate::{
    ArrangeContext, Constraints, EventContext, InputOutcome, MeasureContext, ModalScope, Point,
    PointerButton, PointerEvent, PointerKind, Signal, Size, SurfaceKind,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

struct FixedPlacementHost {
    placements: Vec<(&'static str, Rect)>,
    children: RefCell<Vec<Element>>,
}
impl FixedPlacementHost {
    fn new(placements: Vec<(&'static str, Rect)>, children: Vec<Element>) -> Self {
        Self {
            placements,
            children: RefCell::new(children),
        }
    }
}
impl Component for FixedPlacementHost {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut *self.children.borrow_mut())
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, _: Size) -> Result<(), RuntimeError> {
        let count = cx.len();
        for index in 0..count {
            let key = cx.measurement().key(index)?.to_owned();
            if let Some(&(_, rect)) = self.placements.iter().find(|&&(k, _)| k == key) {
                cx.place(index, rect)?;
            }
        }
        Ok(())
    }
}

struct HoverTracker {
    hovered: Rc<Cell<bool>>,
    measures: Rc<Cell<usize>>,
    foreground_hit: Option<Rect>,
}
impl Component for HoverTracker {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        self.measures.set(self.measures.get() + 1);
        Ok(Size::from([50, 40]))
    }
    fn hover_changed(&mut self, _: &mut EventContext, hovered: bool) {
        self.hovered.set(hovered);
    }
    fn hit_test_foreground(&self, point: Point) -> bool {
        self.foreground_hit.is_some_and(|r| r.contains(point))
    }
}

struct CapturingControl {
    releases: Rc<Cell<usize>>,
}
impl Component for CapturingControl {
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
                cx.capture_pointer()?;
                Ok(InputOutcome::Handled)
            }
            PointerKind::Release(PointerButton::Primary) => {
                self.releases.set(self.releases.get() + 1);
                Ok(InputOutcome::Handled)
            }
            _ => Ok(InputOutcome::Ignored),
        }
    }
}

struct SurfaceOwner {
    open: Signal<bool>,
    is_open: bool,
    kind: SurfaceKind,
    dismissed: Rc<Cell<usize>>,
    popup: RefCell<Option<Element>>,
}
impl Component for SurfaceOwner {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.is_open = cx.read(&self.open)?;
        Ok(())
    }
    fn take_children(&mut self) -> Vec<Element> {
        self.popup.borrow_mut().take().into_iter().collect()
    }
    fn child_visible(&self, _: &str) -> bool {
        self.is_open
    }
    fn child_surface(&self, _: &str) -> Option<SurfaceKind> {
        Some(self.kind)
    }
    fn dismiss_surface(
        &mut self,
        _: &mut EventContext,
        _: crate::SurfaceDismissal,
    ) -> Result<(), RuntimeError> {
        self.dismissed.set(self.dismissed.get() + 1);
        self.open.set(false)?;
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::from([30, 20]))
    }
}

struct FixedSizeBox(Size);
impl Component for FixedSizeBox {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(self.0)
    }
}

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

#[test]
fn text_admission_and_ime_sanitizers_enforce_limits_and_characters() {
    use crate::{
        TextEditError, TextPreedit,
        host::{sanitize_commit, sanitize_preedit},
    };
    let at_limit = "a".repeat(TextEditError::MAX_TEXT_BYTES);
    let over_limit = "a".repeat(TextEditError::MAX_TEXT_BYTES + 1);

    assert_eq!(TextEditError::check_single_line("hello"), Ok(()));
    assert_eq!(TextEditError::check_single_line(&at_limit), Ok(()));
    assert_eq!(
        TextEditError::check_single_line(&over_limit),
        Err(TextEditError::TooLarge)
    );
    for invalid in [
        "a\nb",
        "a\tb",
        "a\rb",
        "a\u{0}b",
        "a\u{2028}b",
        "a\u{2029}b",
    ] {
        assert_eq!(
            TextEditError::check_single_line(invalid),
            Err(TextEditError::InvalidText)
        );
    }

    assert_eq!(TextEditError::check_multiline("a\nb\tc"), Ok(()));
    assert_eq!(TextEditError::check_multiline(&at_limit), Ok(()));
    assert_eq!(
        TextEditError::check_multiline(&over_limit),
        Err(TextEditError::TooLarge)
    );
    for invalid in ["a\rb", "a\u{0}b", "a\u{2028}b", "a\u{2029}b"] {
        assert_eq!(
            TextEditError::check_multiline(invalid),
            Err(TextEditError::InvalidText)
        );
    }

    assert_eq!(
        sanitize_preedit("åä", Some(2..4)),
        TextPreedit::new("åä", Some(2..4)).unwrap()
    );
    assert_eq!(sanitize_preedit("a\u{0}b", None), TextPreedit::empty());
    assert_eq!(sanitize_preedit("a\nb", None), TextPreedit::empty());
    assert_eq!(sanitize_preedit("a\u{2028}b", None), TextPreedit::empty());
    assert_eq!(sanitize_preedit("a\u{2029}b", None), TextPreedit::empty());
    assert_eq!(sanitize_preedit(&over_limit, None), TextPreedit::empty());
    assert_eq!(sanitize_preedit("å", Some(1..2)), TextPreedit::empty());
    let reversed = std::ops::Range { start: 2, end: 1 };
    assert_eq!(sanitize_preedit("ab", Some(reversed)), TextPreedit::empty());

    assert_eq!(sanitize_commit("a\u{85}b\u{0}"), Some("ab".to_owned()));
    assert_eq!(sanitize_commit("\u{0}\u{85}\n"), None);
    assert_eq!(sanitize_commit(&at_limit), Some(at_limit));
    assert_eq!(sanitize_commit(&over_limit), None);
}

struct MiniEditor {
    focused: bool,
    session: Signal<u64>,
    current_session: u64,
    preedit: Rc<RefCell<String>>,
    committed: Rc<RefCell<String>>,
}

impl Component for MiniEditor {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.current_session = cx.read(&self.session)?;
        Ok(())
    }

    fn focusable(&self) -> bool {
        true
    }

    fn focus_gained(&mut self, _cx: &mut EventContext) {
        self.focused = true;
    }

    fn focus_lost(&mut self, _cx: &mut EventContext) -> Result<(), RuntimeError> {
        self.focused = false;
        Ok(())
    }

    fn text_input_state(&self) -> Option<crate::TextInputState> {
        self.focused.then(|| crate::TextInputState {
            caret: Rect::new(0.0, 0.0, 1.0, 16.0).unwrap(),
            session: self.current_session,
        })
    }

    fn text_preedit(
        &mut self,
        _cx: &mut EventContext,
        preedit: &crate::TextPreedit,
    ) -> Result<(), RuntimeError> {
        *self.preedit.borrow_mut() = preedit.text().to_owned();
        Ok(())
    }

    fn text_input(&mut self, _cx: &mut EventContext, text: &str) -> Result<(), RuntimeError> {
        self.committed.borrow_mut().push_str(text);
        Ok(())
    }
}

#[test]
fn host_ime_session_tracks_recipient_session_clipped_caret_and_withheld_events() {
    use crate::host::{HostImeSession, NativeImeEvent};
    let mut ui = Runtime::with_fonts(FontSource::none());
    ui.set_viewport(Viewport::new(200.0, 100.0, 1.0).unwrap())
        .unwrap();

    let s1 = ui.signal(1_u64);
    let pre1 = Rc::new(RefCell::new(String::new()));
    let com1 = Rc::new(RefCell::new(String::new()));

    let s2 = ui.signal(1_u64);
    let pre2 = Rc::new(RefCell::new(String::new()));
    let com2 = Rc::new(RefCell::new(String::new()));

    let root = ui
        .mount_tree(Element::new(
            "root",
            FixedPlacementHost::new(
                vec![
                    ("first", Rect::new(0.0, 20.0, 100.0, 24.0).unwrap()),
                    ("second", Rect::new(0.0, 50.0, 100.0, 24.0).unwrap()),
                ],
                vec![
                    Element::new(
                        "first",
                        MiniEditor {
                            focused: false,
                            session: s1.clone(),
                            current_session: 1,
                            preedit: Rc::clone(&pre1),
                            committed: Rc::clone(&com1),
                        },
                    ),
                    Element::new(
                        "second",
                        MiniEditor {
                            focused: false,
                            session: s2.clone(),
                            current_session: 1,
                            preedit: Rc::clone(&pre2),
                            committed: Rc::clone(&com2),
                        },
                    ),
                ],
            ),
        ))
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    let first = ui.find(&root, &["first"]).unwrap().unwrap();
    let second = ui.find(&root, &["second"]).unwrap().unwrap();
    ui.focus(&first).unwrap();
    ui.flush(Duration::ZERO).unwrap();

    let mut ime = HostImeSession::new();
    assert!(ime.reconcile(&ui));
    assert!(ime.wanted());
    assert!(!ime.reconcile(&ui));
    assert!(!ime.is_enabled());

    // Withheld Enabled + Preedit during backoff keep state consistent.
    ime.note(&ui, &NativeImeEvent::Enabled);
    assert!(ime.is_enabled());
    ime.note(
        &ui,
        &NativeImeEvent::Preedit {
            text: "a".into(),
            cursor: None,
        },
    );
    assert!(ime.is_composing());

    // Malformed preedit clears shown preedit while remaining composing.
    ime.receive(
        &mut ui,
        NativeImeEvent::Preedit {
            text: "pending".into(),
            cursor: Some(0..7),
        },
    )
    .unwrap();
    assert_eq!(pre1.borrow().as_str(), "pending");
    ime.receive(
        &mut ui,
        NativeImeEvent::Preedit {
            text: "å".into(),
            cursor: Some(1..2),
        },
    )
    .unwrap();
    assert_eq!(pre1.borrow().as_str(), "");
    assert!(ime.is_composing());

    // Commit strips control characters and ends composing.
    ime.receive(&mut ui, NativeImeEvent::Commit("å\u{0}\u{85}".into()))
        .unwrap();
    assert!(!ime.is_composing());
    assert_eq!(com1.borrow().as_str(), "å");

    // Clipped caret: text_input_state() is None, yet Disabled still clears preedit.
    ime.receive(
        &mut ui,
        NativeImeEvent::Preedit {
            text: "clip".into(),
            cursor: None,
        },
    )
    .unwrap();
    assert_eq!(pre1.borrow().as_str(), "clip");
    ui.set_viewport(Viewport::new(200.0, 4.0, 1.0).unwrap())
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    assert!(ui.text_input_state().is_none());
    ime.receive(&mut ui, NativeImeEvent::Disabled).unwrap();
    assert_eq!(pre1.borrow().as_str(), "");
    assert!(!ime.is_enabled() && !ime.is_composing());

    // Unclip and bump session: stale session refuses commit, reconcile starts fresh.
    ui.set_viewport(Viewport::new(200.0, 100.0, 1.0).unwrap())
        .unwrap();
    s1.set(2).unwrap();
    ui.flush(Duration::ZERO).unwrap();
    ime.note(&ui, &NativeImeEvent::Enabled);
    assert!(
        !ime.is_enabled(),
        "stale session ignores Enabled before reconcile"
    );
    assert!(ime.reconcile(&ui));
    ime.receive(&mut ui, NativeImeEvent::Enabled).unwrap();
    assert!(ime.is_enabled());

    // Focus moves during the leading flush of receive: commit never leaks to second.
    let target = second.clone();
    let _task = ui.defer(move |ui| ui.focus(&target)).unwrap();
    ime.receive(&mut ui, NativeImeEvent::Commit("stale".into()))
        .unwrap();
    assert_eq!(ui.focused(), Some(second));
    assert_eq!(com1.borrow().as_str(), "å");
    assert_eq!(com2.borrow().as_str(), "");
    assert!(!ime.is_composing());
}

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

#[test]
fn clipped_caret_keeps_text_input_active_and_clears_preedit_after_reconcile_and_discarded_commits()
{
    use crate::TextEditError;
    use crate::host::{HostImeSession, NativeImeEvent};

    let mut ui = Runtime::with_fonts(FontSource::none());
    ui.set_viewport(Viewport::new(200.0, 100.0, 1.0).unwrap())
        .unwrap();
    let session = ui.signal(1_u64);
    let preedit = Rc::new(RefCell::new(String::new()));
    let committed = Rc::new(RefCell::new(String::new()));

    let root = ui
        .mount_tree(Element::new(
            "root",
            FixedPlacementHost::new(
                vec![("editor", Rect::new(0.0, 20.0, 100.0, 24.0).unwrap())],
                vec![Element::new(
                    "editor",
                    MiniEditor {
                        focused: false,
                        session,
                        current_session: 1,
                        preedit: Rc::clone(&preedit),
                        committed: Rc::clone(&committed),
                    },
                )],
            ),
        ))
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    let editor = ui.find(&root, &["editor"]).unwrap().unwrap();
    ui.focus(&editor).unwrap();
    ui.flush(Duration::ZERO).unwrap();

    let mut ime = HostImeSession::new();
    assert!(ime.reconcile(&ui));
    ime.receive(&mut ui, NativeImeEvent::Enabled).unwrap();

    // Discarded commits (empty, control-only, oversized) must clear visible preedit.
    let oversized = "x".repeat(TextEditError::MAX_TEXT_BYTES + 1);
    for discarded in ["", "\u{0}\u{85}", oversized.as_str()] {
        ime.receive(
            &mut ui,
            NativeImeEvent::Preedit {
                text: "pending".into(),
                cursor: Some(0..7),
            },
        )
        .unwrap();
        assert_eq!(preedit.borrow().as_str(), "pending");
        ime.receive(&mut ui, NativeImeEvent::Commit(discarded.to_owned()))
            .unwrap();
        assert_eq!(
            preedit.borrow().as_str(),
            "",
            "discarded commit must clear previous preedit"
        );
        assert!(!ime.is_composing());
    }
    assert_eq!(committed.borrow().as_str(), "");

    // Clipped caret: interaction_state().text_input_active stays true, AND
    // reconcile() followed by Disabled still clears the editor's preedit.
    ime.receive(
        &mut ui,
        NativeImeEvent::Preedit {
            text: "clipped".into(),
            cursor: None,
        },
    )
    .unwrap();
    assert_eq!(preedit.borrow().as_str(), "clipped");
    ui.set_viewport(Viewport::new(200.0, 4.0, 1.0).unwrap())
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    assert!(ui.text_input_state().is_none());
    assert!(
        ui.interaction_state().text_input_active,
        "text_input_active remains true while caret is clipped"
    );
    assert!(ime.reconcile(&ui));
    assert!(!ime.wanted());
    ime.receive(&mut ui, NativeImeEvent::Disabled).unwrap();
    assert_eq!(
        preedit.borrow().as_str(),
        "",
        "Disabled after clipped-caret reconcile must clear preedit"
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
