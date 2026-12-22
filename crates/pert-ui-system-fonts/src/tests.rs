use super::*;
use pert_ui_runtime::{
    Component, DrawError, Element, FontStyle, FontWeight, MeasureContext, Painter,
    ParagraphDirection, Runtime, RuntimeError, Size, TextError, TextFormat, TextStyle,
    UpdateContext, Viewport,
};
use std::time::Duration;

struct Probe {
    text: &'static str,
    format: TextFormat,
}

impl Component for Probe {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        _: pert_ui_runtime::Constraints,
    ) -> Result<Size, RuntimeError> {
        let layout = cx.text(self.text, None, self.format)?;
        let _para = cx.paragraph(self.text, None, self.format, ParagraphDirection::Auto)?;
        Ok(layout.size())
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        let layout = painter.text(self.text, None, self.format)?;
        layout.paint(
            painter,
            pert_ui_runtime::Point::ZERO,
            pert_ui_runtime::Color::WHITE,
        )
    }
}

#[test]
fn load_face_from_path_skips_missing_files_and_surfaces_real_io_errors() {
    let missing = std::env::temp_dir().join("pert-ui-nonexistent-font-file-42.ttf");
    assert!(matches!(
        load_face_from_path(&missing, 0, FontSource::MAX_DISCOVERED_FACE_BYTES).unwrap(),
        sfnt::FaceLoad::Skipped
    ));
    // Passing a directory (with or without a trailing separator, such as
    // `std::env::temp_dir()` on Windows) surfaces a typed
    // `FontDiscoveryError::Io` rather than silently skipping.
    for dir in [
        std::env::temp_dir(),
        PathBuf::from(env!("CARGO_MANIFEST_DIR")),
    ] {
        let err = load_face_from_path(&dir, 0, FontSource::MAX_DISCOVERED_FACE_BYTES).unwrap_err();
        assert!(
            matches!(err, FontDiscoveryError::Io { ref path, .. } if path == &dir),
            "expected FontDiscoveryError::Io for directory path {dir:?}, got {err:?}"
        );
    }
}

#[test]
fn face_covers_with_outline_handles_decomposed_accents_and_rejects_blank_base() {
    let noto = FontData::from_static(pert_ui_noto::SANS);
    assert!(face_covers_with_outline(&noto, &['A']));
    // Decomposed `e` + combining acute accent folds to precomposed `é`.
    assert!(face_covers_with_outline(&noto, &['e', '\u{0301}']));
    // Space has no outline and is non-combining -> rejected.
    assert!(!face_covers_with_outline(&noto, &[' ']));
}

#[test]
fn system_fonts_smoke_discovers_roles_and_renders_mixed_scripts_with_ink() {
    let mut ui = Runtime::with_fonts(system_fonts());
    match (
        ui.fonts().default_font(FontRole::Body),
        ui.fonts().default_font(FontRole::Monospace),
    ) {
        (Ok(_), Ok(_)) => {}
        (Err(RuntimeError::Text(TextError::NoFont)), _)
        | (_, Err(RuntimeError::Text(TextError::NoFont))) => return,
        (body, mono) => panic!("unexpected discovery error: body={body:?} mono={mono:?}"),
    }
    ui.set_viewport(Viewport::new(400.0, 200.0, 1.0).unwrap())
        .unwrap();
    let format = TextFormat::new(TextStyle::Body)
        .with_weight(FontWeight::BOLD)
        .with_font_style(FontStyle::Italic);
    ui.mount_tree(Element::new(
        "probe",
        Probe {
            text: "Hello 世界 مرحبا ❤️ 😀",
            format,
        },
    ))
    .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    let display_list = ui.paint().unwrap();
    assert!(
        !display_list.is_empty(),
        "system font rendering must emit visible draw commands"
    );
}
