//! The background of the scene.

use super::*;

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
