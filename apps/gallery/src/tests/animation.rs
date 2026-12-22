//! Exercise the real preview through the gallery's focus and frame routing.
use super::support::*;
use pert_ui::testing::HostIntegration;
use pert_ui::{CommandKey, CommandKeyInput, KeyAction, prelude::*};
use std::time::Duration;

fn pixels(ui: &mut Runtime) -> Vec<u8> {
    ui.paint()
        .unwrap()
        .images()
        .iter()
        .find(|i| (i.width(), i.height()) == (320, 256))
        .unwrap()
        .pixels()
        .to_vec()
}

#[test]
fn animation_clock_belongs_to_the_visible_preview() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "particles");
    let screen = find(&ui, &page(&ui, &root, "particles"), "amiga-screen");
    ui.focus(&screen).unwrap();
    assert!(ui.next_deadline().is_none());
    press(&mut ui, KeyCode::KeyP);
    let initial = pixels(&mut ui);
    ui.flush(Duration::from_millis(50)).unwrap();
    assert!(initial != pixels(&mut ui));
    press(&mut ui, KeyCode::KeyR);
    assert!(initial == pixels(&mut ui));
    press(&mut ui, KeyCode::KeyP);
    assert!(ui.next_deadline().is_none());
    press(&mut ui, KeyCode::Digit2);
    assert!(initial != pixels(&mut ui));
    press(&mut ui, KeyCode::KeyP);
    assert!(ui.next_deadline().is_some());
    choose_setting(&mut ui, 2, 1);
    assert!(ui.next_deadline().is_none());
    choose_setting(&mut ui, 2, 0);
    assert!(ui.next_deadline().is_some());
    open(&mut ui, &root, "layout");
    assert!(ui.next_deadline().is_none());
}

#[test]
fn animation_effects_switch_and_repeat_does_not_cycle_the_palette() {
    let (mut ui, root) = mounted();
    for key in ["pixels", "scrollers", "vectors"] {
        open(&mut ui, &root, key);
        let screen = find(&ui, &page(&ui, &root, key), "amiga-screen");
        ui.focus(&screen).unwrap();
        settle(&mut ui);
        if key != "vectors" {
            let first = pixels(&mut ui);
            ui.key_input(KeyCode::Space, KeyAction::Press).unwrap();
            settle(&mut ui);
            let changed = pixels(&mut ui);
            assert!(first != changed);
            ui.key_input(KeyCode::Space, KeyAction::Press).unwrap();
            ui.key_input(KeyCode::Space, KeyAction::Release).unwrap();
            settle(&mut ui);
            assert!(changed == pixels(&mut ui));
            press(&mut ui, KeyCode::Digit2);
            assert!(changed != pixels(&mut ui));
        } else {
            press(&mut ui, KeyCode::Digit1);
            let before = ui.paint().unwrap().commands().len();
            press(&mut ui, KeyCode::Digit2);
            assert!(ui.paint().unwrap().commands().len() > before);
        }
    }
}

#[test]
fn animation_drag_starts_playback_and_the_field_owns_its_keys() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "scrollers");
    let view = page(&ui, &root, "scrollers");
    let screen = find(&ui, &view, "amiga-screen");
    let (x, y) = center_of(&ui, &screen);
    let initial = pixels(&mut ui);
    drag_between(&mut ui, (x, y), (x, y - 48.));
    assert_eq!(ui.focused(), Some(screen.clone()));
    assert!(ui.next_deadline().is_some());
    assert!(initial != pixels(&mut ui));
    press(&mut ui, KeyCode::KeyP);
    let paused = pixels(&mut ui);
    let field = find(&ui, &view, "greeting");
    ui.focus(&field).unwrap();
    press(&mut ui, KeyCode::Digit2);
    assert!(paused == pixels(&mut ui));
    press(&mut ui, KeyCode::Home);
    ui.text_input("HELLO ").unwrap();
    settle(&mut ui);
    assert!(paused != pixels(&mut ui));
}

fn starfield() -> Runtime {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "particles");
    let screen = find(&ui, &page(&ui, &root, "particles"), "amiga-screen");
    ui.focus(&screen).unwrap();
    settle(&mut ui);
    ui
}

#[test]
fn focus_loss_matches_releasing_every_held_control() {
    fn run(lose_focus: bool) -> Vec<u8> {
        let mut ui = starfield();
        press(&mut ui, KeyCode::KeyP);
        let keys = [
            KeyCode::ArrowRight,
            KeyCode::ArrowUp,
            KeyCode::ShiftLeft,
            KeyCode::Space,
        ];
        for code in keys {
            ui.key_input(code, KeyAction::Press).unwrap();
        }
        ui.flush(Duration::from_millis(50)).unwrap();
        if lose_focus {
            ui.clear_focus();
        } else {
            for code in keys {
                ui.key_input(code, KeyAction::Release).unwrap();
            }
        }
        settle(&mut ui);
        ui.flush(Duration::from_millis(100)).unwrap();
        pixels(&mut ui)
    }
    assert!(run(true) == run(false));
}

#[test]
fn resetting_a_paused_starfield_keeps_warp_until_space_is_released() {
    let mut ui = starfield();
    let still = pixels(&mut ui);
    ui.key_input(KeyCode::Space, KeyAction::Press).unwrap();
    settle(&mut ui);
    let trails = pixels(&mut ui);
    assert!(still != trails);
    press(&mut ui, KeyCode::KeyR);
    assert!(trails == pixels(&mut ui));
    ui.key_input(KeyCode::Space, KeyAction::Release).unwrap();
    settle(&mut ui);
    assert!(still == pixels(&mut ui));
}

#[test]
fn pressing_another_arrow_only_steps_the_new_direction() {
    let mut ui = starfield();
    press(&mut ui, KeyCode::ArrowRight);
    press(&mut ui, KeyCode::ArrowUp);
    let diagonal = pixels(&mut ui);
    press(&mut ui, KeyCode::KeyR);
    ui.key_input(KeyCode::ArrowRight, KeyAction::Press).unwrap();
    press(&mut ui, KeyCode::ArrowUp);
    assert!(diagonal == pixels(&mut ui));
}

#[test]
fn two_physical_left_arrows_share_one_direction_until_both_are_released() {
    fn run(release: Option<KeyCode>) -> Vec<u8> {
        let mut ui = starfield();
        press(&mut ui, KeyCode::KeyP);
        ui.key_input(KeyCode::ArrowLeft, KeyAction::Press).unwrap();
        if let Some(physical) = release {
            // Simulate NumPad 4 with NumLock off alongside the ordinary arrow.
            ui.command_key_input(CommandKeyInput {
                physical: KeyCode::Native(42),
                action: KeyAction::Press,
                base: Some(CommandKey::Named(KeyCode::ArrowLeft)),
                logical: Some(CommandKey::Named(KeyCode::ArrowLeft)),
                has_text: false,
                composing: false,
            })
            .unwrap();
            ui.key_input(physical, KeyAction::Release).unwrap();
        }
        ui.flush(Duration::from_millis(50)).unwrap();
        let remaining = if release == Some(KeyCode::ArrowLeft) {
            KeyCode::Native(42)
        } else {
            KeyCode::ArrowLeft
        };
        ui.key_input(remaining, KeyAction::Release).unwrap();
        ui.flush(Duration::from_millis(100)).unwrap();
        pixels(&mut ui)
    }
    let one = run(None);
    assert!(one == run(Some(KeyCode::ArrowLeft)));
    assert!(one == run(Some(KeyCode::Native(42))));
}

#[test]
fn welcome_link_opens_a_still_wave_and_only_the_playing_preview_ticks() {
    let (mut ui, root) = mounted();
    let welcome = page(&ui, &root, "welcome");
    let link = find(&ui, &welcome, "vectors");
    assert!(ui.reveal(&link).unwrap().is_revealed());
    settle(&mut ui);
    assert!(ui.next_deadline().is_none());
    click(&mut ui, &link);
    settle(&mut ui);
    let view = page(&ui, &root, "vectors");
    let screen = find(&ui, &view, "amiga-screen");
    ui.focus(&screen).unwrap();
    settle(&mut ui);
    assert!(ui.next_deadline().is_none());
    assert!(
        text(&ui, "instructions")
            .iter()
            .any(|s| s.contains("Waveform"))
    );
    let still = ui.paint().unwrap().vectors().to_vec();
    press(&mut ui, KeyCode::ArrowUp);
    assert!(still != ui.paint().unwrap().vectors());
    let palette = ui.paint().unwrap().gradients().to_vec();
    press(&mut ui, KeyCode::Space);
    assert!(palette != ui.paint().unwrap().gradients());
    press(&mut ui, KeyCode::KeyR);
    assert!(still == ui.paint().unwrap().vectors());
    press(&mut ui, KeyCode::KeyP);
    let frame = ui.flush(ui.now() + Duration::from_millis(50)).unwrap();
    assert_eq!(frame.components_updated, 1);
    assert!(still != ui.paint().unwrap().vectors());
    press(&mut ui, KeyCode::KeyP);
    assert!(ui.next_deadline().is_none());
    press(&mut ui, KeyCode::Digit1);
    assert!(
        text(&ui, "instructions")
            .iter()
            .any(|s| s.contains("Wireframe"))
    );
    press(&mut ui, KeyCode::Digit3);
    assert!(still == ui.paint().unwrap().vectors());
    press(&mut ui, KeyCode::KeyP);
    choose_setting(&mut ui, 2, 1);
    assert!(ui.next_deadline().is_none());
    choose_setting(&mut ui, 2, 0);
    assert!(ui.next_deadline().is_some());
    open(&mut ui, &root, "welcome");
    assert!(ui.next_deadline().is_none());
}

#[test]
fn welcome_scroll_starts_without_input_and_respects_motion_and_visibility() {
    fn banner(ui: &mut Runtime) -> Vec<u8> {
        ui.paint()
            .unwrap()
            .images()
            .iter()
            .find(|image| image.height() == 132 && image.width() > 320)
            .unwrap()
            .pixels()
            .to_vec()
    }
    let (mut ui, root) = mounted();
    let first = banner(&mut ui);
    let frame = ui.flush(Duration::from_millis(50)).unwrap();
    assert_eq!(frame.components_updated, 1);
    assert!(first != banner(&mut ui));
    ui.ui_settings()
        .set_motion(pert_ui::MotionPreference::Reduced)
        .unwrap();
    settle(&mut ui);
    assert!(ui.next_deadline().is_none());
    let still = banner(&mut ui);
    ui.flush(ui.now() + Duration::from_secs(1)).unwrap();
    assert!(still == banner(&mut ui));
    ui.ui_settings()
        .set_motion(pert_ui::MotionPreference::Full)
        .unwrap();
    settle(&mut ui);
    assert!(ui.next_deadline().is_some());
    assert!(first == banner(&mut ui));
    open(&mut ui, &root, "layout");
    assert!(ui.next_deadline().is_none());
}
