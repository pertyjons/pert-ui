//! Integration tests for `pert_ui::system_fonts()`, fixed-source isolation
//! under Cargo feature unification, the `PERT_UI_FORBID_SYSTEM_FONTS` tripwire
//! (with positive control), empty Fontconfig handling, and visible-ink CPU output.

use pert_ui::host::{FontDiscoveryError, Viewport};
use pert_ui::prelude::*;
use pert_ui::{FontData, FontError, FontRole, FontSource};
use std::process::Command;
use std::time::Duration;

const SUBPROCESS_CHILD_ENV: &str = "PERT_UI_SYSTEM_FONTS_SUBPROCESS";

fn is_subprocess_child() -> bool {
    std::env::var_os(SUBPROCESS_CHILD_ENV).is_some()
}

fn run_subprocess(test_name: &str, envs: &[(&str, Option<&str>)]) {
    let exe = std::env::current_exe().expect("current test executable path");
    let mut cmd = Command::new(exe);
    cmd.args(["--exact", test_name, "--nocapture"]);
    cmd.env(SUBPROCESS_CHILD_ENV, "1");
    for &(key, value) in envs {
        match value {
            Some(v) => {
                cmd.env(key, v);
            }
            None => {
                cmd.env_remove(key);
            }
        }
    }
    let output = cmd.output().expect("spawn subprocess test");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "subprocess `{test_name}` failed (status={:?})\nstdout:\n{stdout}\nstderr:\n{stderr}",
        output.status,
    );
    assert!(
        stdout.contains("1 passed;"),
        "subprocess `{test_name}` did not execute exactly 1 test (renamed or missing?)\nstdout:\n{stdout}\nstderr:\n{stderr}",
    );
}

#[test]
fn fixed_source_reference_workload_is_isolated_under_feature_unification() {
    if !is_subprocess_child() {
        run_subprocess(
            "system_fonts::fixed_source_reference_workload_is_isolated_under_feature_unification",
            &[("PERT_UI_FORBID_SYSTEM_FONTS", Some("1"))],
        );
        return;
    }

    let fixed = FontSource::fixed(
        FontData::from_static(pert_ui_noto::SANS),
        FontData::from_static(pert_ui_noto::SANS_MONO),
    )
    .expect("valid Noto fixed source");
    let mut ui = Runtime::with_fonts(fixed);
    ui.set_viewport(Viewport::new(400.0, 200.0, 1.0).unwrap())
        .unwrap();
    let draft = ui.signal("Hello 世界!".to_owned());
    ui.mount_tree(Element::new(
        "root",
        Column::new([
            Element::new("label", Label::new("Fixed reference label")),
            Element::new("field", TextField::new(draft)),
        ]),
    ))
    .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    let dl = ui.paint().unwrap();
    assert!(!dl.is_empty());

    // Icon-only work under `FontSource::none()` also never touches OS discovery.
    let mut empty = Runtime::with_fonts(FontSource::none());
    empty
        .set_viewport(Viewport::new(100.0, 100.0, 1.0).unwrap())
        .unwrap();
    empty
        .mount_tree(Element::new(
            "icon",
            Label::new(RichText::new().icon(Icon::Add)),
        ))
        .unwrap();
    empty.flush(Duration::ZERO).unwrap();
    assert!(!empty.paint().unwrap().is_empty());

    // System source with both roles overridden never triggers OS discovery either.
    let mut overridden = Runtime::with_fonts(pert_ui::system_fonts());
    let custom = overridden
        .fonts()
        .register(FontData::from_static(pert_ui_noto::SANS))
        .unwrap();
    overridden
        .fonts()
        .set_default(FontRole::Body, custom.clone())
        .unwrap();
    overridden
        .fonts()
        .set_default(FontRole::Monospace, custom)
        .unwrap();
    overridden
        .set_viewport(Viewport::new(200.0, 100.0, 1.0).unwrap())
        .unwrap();
    overridden
        .mount_tree(Element::new("lbl", Label::new("ASCII only")))
        .unwrap();
    overridden.flush(Duration::ZERO).unwrap();
    assert!(!overridden.paint().unwrap().is_empty());
}

#[test]
fn system_fonts_tripwire_positive_control_fires_typed_error() {
    if !is_subprocess_child() {
        run_subprocess(
            "system_fonts::system_fonts_tripwire_positive_control_fires_typed_error",
            &[("PERT_UI_FORBID_SYSTEM_FONTS", Some("1"))],
        );
        return;
    }

    let ui = Runtime::with_fonts(pert_ui::system_fonts());
    let err = ui.fonts().default_font(FontRole::Body).unwrap_err();
    assert!(
        matches!(
            err,
            RuntimeError::Font(FontError::Discovery(FontDiscoveryError::Unavailable(_)))
        ),
        "expected FontDiscoveryError::Unavailable from tripwire, got {err:?}"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn empty_fontconfig_yields_no_font_cleanly_in_runtime_and_app() {
    use pert_ui::TextError;
    if !is_subprocess_child() {
        let path = std::env::temp_dir().join(format!(
            "pert-ui-empty-fontconfig-{}.conf",
            std::process::id()
        ));
        std::fs::write(
            &path,
            r#"<?xml version="1.0"?>
<!DOCTYPE fontconfig SYSTEM "urn:fontconfig:fonts.dtd">
<fontconfig></fontconfig>
"#,
        )
        .expect("write empty fontconfig file");
        let path_str = path.to_str().expect("UTF-8 temp path");
        run_subprocess(
            "system_fonts::empty_fontconfig_yields_no_font_cleanly_in_runtime_and_app",
            &[
                ("FONTCONFIG_FILE", Some(path_str)),
                ("PERT_UI_FORBID_SYSTEM_FONTS", None),
            ],
        );
        let _ = std::fs::remove_file(&path);
        return;
    }

    let ui = Runtime::with_fonts(pert_ui::system_fonts());
    assert_eq!(
        ui.fonts().default_font(FontRole::Body).unwrap_err(),
        RuntimeError::Text(TextError::NoFont)
    );
    assert_eq!(
        ui.fonts().default_font(FontRole::Monospace).unwrap_err(),
        RuntimeError::Text(TextError::NoFont)
    );

    #[cfg(feature = "native")]
    {
        // `App::new` defaults to `pert_ui::system_fonts()`, so empty Fontconfig
        // yields `TextError::NoFont` without passing `.fonts(...)`.
        let err = App::new("Empty Fontconfig", |_ui| Ok(()))
            .headless()
            .unwrap_err();
        assert!(
            matches!(
                err,
                AppError::Runtime(RuntimeError::Text(TextError::NoFont))
            ),
            "expected AppError::Runtime(TextError::NoFont), got {err:?}"
        );
    }
}

#[cfg(feature = "native")]
#[test]
fn headless_app_with_system_fonts_renders_bold_italic_oblique_and_fallback() {
    use pert_ui::TextError;
    let started = App::new("System Fonts Smoke", |ui| {
        let draft = ui.signal("Editable 世界 مرحبا ❤️ 😀".to_owned());
        ui.mount_tree(Element::new(
            "root",
            Column::new([
                Element::new("regular", Label::new("Regular Hello 世界 مرحبا ❤️ 😀")),
                Element::new("bold", Label::new("Bold text").weight(FontWeight::BOLD)),
                Element::new(
                    "italic",
                    Label::new("Italic text").font_style(FontStyle::Italic),
                ),
                Element::new(
                    "oblique",
                    Label::new("Oblique text").font_style(FontStyle::Oblique),
                ),
                Element::new(
                    "mono",
                    Label::new("0123456789 monospace").style(TextStyle::Monospace),
                ),
                Element::new("field", TextField::new(draft)),
            ]),
        ))?;
        Ok(())
    })
    .fonts(pert_ui::system_fonts())
    .headless();

    match started {
        Ok(mut app) => {
            app.runtime_mut()
                .set_viewport(Viewport::new(480.0, 320.0, 1.0).unwrap())
                .unwrap();
            app.runtime_mut().flush(Duration::ZERO).unwrap();
            let dl = app.runtime_mut().paint().unwrap();
            assert!(!dl.is_empty());
            app.shutdown().unwrap();
        }
        Err(AppError::Runtime(RuntimeError::Text(TextError::NoFont))) => {
            // Fontless container environment: NoFont is the defined outcome.
        }
        Err(other) => panic!("unexpected system-fonts headless startup failure: {other:?}"),
    }
}

#[cfg(feature = "cpu")]
#[test]
fn system_fonts_cpu_render_produces_visible_ink_pixels() {
    use pert_ui::TextError;
    fn render_sample(text: &str, style: TextStyle, weight: FontWeight) -> Option<Vec<u8>> {
        let mut ui = Runtime::with_fonts(pert_ui::system_fonts());
        match (
            ui.fonts().default_font(FontRole::Body),
            ui.fonts().default_font(FontRole::Monospace),
        ) {
            (Ok(_), Ok(_)) => {}
            (Err(RuntimeError::Text(TextError::NoFont)), _)
            | (_, Err(RuntimeError::Text(TextError::NoFont))) => return None,
            (body, mono) => {
                panic!("unexpected system-font role error: body={body:?}, mono={mono:?}")
            }
        }
        ui.set_viewport(Viewport::new(280.0, 64.0, 1.0).unwrap())
            .unwrap();
        ui.mount_tree(Element::new(
            "lbl",
            Label::new(text).style(style).weight(weight),
        ))
        .unwrap();
        ui.flush(Duration::ZERO).unwrap();
        let dl = ui.paint().unwrap();
        let mut renderer = pert_ui::cpu::CpuRenderer::new();
        let frame = renderer.render(&dl).unwrap();
        Some(frame.pixels().to_vec())
    }

    fn count_ink(pixels: &[u8]) -> usize {
        let (chunks, _) = pixels.as_chunks::<4>();
        let background = chunks[0];
        chunks.iter().filter(|&&px| px != background).count()
    }

    let Some(regular) = render_sample("Hello world", TextStyle::Body, FontWeight::NORMAL) else {
        // Fontless environment (`TextError::NoFont`).
        return;
    };
    let bold = render_sample("Hello world", TextStyle::Body, FontWeight::BOLD)
        .expect("bold body sample after body resolved");
    let mono = render_sample("0123456789", TextStyle::Monospace, FontWeight::NORMAL)
        .expect("monospace sample after monospace resolved");
    let mixed = render_sample("世界 مرحبا", TextStyle::Body, FontWeight::NORMAL)
        .expect("non-Latin sample after body resolved");

    assert!(
        count_ink(&regular) > 40,
        "regular system body text produced too little ink: {}",
        count_ink(&regular)
    );
    assert!(
        count_ink(&bold) > 40,
        "bold system body text produced too little ink: {}",
        count_ink(&bold)
    );
    assert_ne!(
        regular, bold,
        "bold system body render should differ visually from regular body render"
    );
    assert!(
        count_ink(&mono) > 40,
        "system monospace text produced too little ink: {}",
        count_ink(&mono)
    );
    // Pure non-Latin sample has no Latin characters to mask blank output;
    // either fallback glyphs or visible `.notdef` boxes must draw ink.
    assert!(
        count_ink(&mixed) > 20,
        "non-Latin system text produced no visible output: {}",
        count_ink(&mixed)
    );
}
