use super::*;

#[test]
fn every_screenshot_theme_installs_in_its_mode() {
    for (name, choice) in ScreenshotTheme::NAMES {
        let ui = crate::noto_runtime();
        let theme = ui.theme();
        choice.install(&theme).unwrap();
        let light = matches!(
            choice,
            ScreenshotTheme::Light | ScreenshotTheme::Code | ScreenshotTheme::Aqua
        );
        let mode = if light {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        };
        assert_eq!(theme.mode().unwrap(), mode, "{name}");
    }
}
