use std::{cell::RefCell, rc::Rc, time::Duration};

use pert_ui_material_symbols::MaterialSymbols;
use pert_ui_runtime::{
    Color, Component, Constraints, DrawCommand, DrawError, Element, FontData, FontError,
    FontManager, FontRole, FontSource, Icon, IconSource, MeasureContext, Painter, Point, Rect,
    RichText, Runtime, RuntimeError, Size, TextStyle, UpdateContext, Viewport,
};

use super::*;

fn icon_only_runtime() -> Runtime {
    let ui = Runtime::with_fonts(FontSource::none());
    ui.set_viewport(Viewport::new(320.0, 120.0, 1.0).unwrap())
        .unwrap();
    ui
}

#[test]
fn bundled_font_header_and_catalog_ordering() {
    assert!(FONT_BYTES.starts_with(b"OTTO"));
    assert_eq!(FONT_BYTES.len(), 339_168);
    let mut prev: Option<&str> = None;
    let mut count = 0usize;
    for name in MaterialIcons::names() {
        if let Some(p) = prev {
            assert!(p < name, "catalog not strictly sorted: {p} >= {name}");
        }
        prev = Some(name);
        count += 1;
    }
    assert!(count > 2_000);
    assert_eq!(MaterialIcons::codepoint("10k"), Some(LIVENESS_PROBE));
    assert_eq!(MaterialIcons::codepoint("folder_open"), Some('\u{e2c8}'));
    assert_eq!(MaterialIcons::codepoint(""), None);
}

#[test]
fn full_catalog_resolves_and_unknown_names_fail() {
    let ui = icon_only_runtime();
    let icons = MaterialIcons::register(&ui.fonts()).unwrap();
    let mut seen = 0usize;
    for name in MaterialIcons::names() {
        let glyph = icons
            .icon(name)
            .unwrap_or_else(|e| panic!("failed to resolve `{name}`: {e}"));
        assert_eq!(glyph, icons.icon(name).unwrap());
        seen += 1;
    }
    assert!(seen > 2_000);
    assert_eq!(
        icons.icon("absent_name"),
        Err(RuntimeError::Font(FontError::UnknownIcon(
            "absent_name".into()
        )))
    );
}

#[test]
fn closed_runtime_and_foreign_runtime_refusals() {
    let ui_a = icon_only_runtime();
    let ui_b = icon_only_runtime();
    let fonts_a = ui_a.fonts();
    let icons_a = MaterialIcons::register(&fonts_a).unwrap();
    let glyph_a = icons_a.icon("folder_open").unwrap();

    assert_eq!(
        ui_b.icons().set(Icon::Folder, glyph_a),
        Err(RuntimeError::Font(FontError::ForeignFont))
    );

    drop(ui_a);
    assert_eq!(
        MaterialIcons::register(&fonts_a).unwrap_err(),
        RuntimeError::Closed
    );
    assert_eq!(
        icons_a.icon("folder_open").unwrap_err(),
        RuntimeError::Closed
    );
    assert_eq!(
        icons_a.icon("absent_name").unwrap_err(),
        RuntimeError::Closed
    );
}

#[test]
fn lookup_never_registers_duplicates_and_register_enforces_lifecycle() {
    let ui = icon_only_runtime();
    let fonts = ui.fonts();
    let icons = MaterialIcons::register(&fonts).unwrap();
    let id = icons.font();

    for _ in 1..FontManager::MAX_CUSTOM_FAMILIES {
        let _ = fonts
            .register(FontData::from_static(pert_ui_noto::SANS))
            .unwrap();
    }
    assert_eq!(
        fonts.register(FontData::from_static(pert_ui_noto::SANS)),
        Err(RuntimeError::Font(FontError::TooLarge))
    );
    for name in ["folder_open", "expand_circle_down", "settings", "save"] {
        let _ = icons.icon(name).unwrap();
    }
    assert_eq!(icons.font(), id);

    struct WriteInUpdate(FontManager, Rc<RefCell<Option<RuntimeError>>>);
    impl Component for WriteInUpdate {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            *self.1.borrow_mut() = MaterialIcons::register(&self.0).err();
            Ok(())
        }
        fn paint(&self, _: &mut Painter) -> Result<(), DrawError> {
            Ok(())
        }
    }
    let mut ui = icon_only_runtime();
    let err = Rc::new(RefCell::new(None));
    ui.mount_tree(Element::new("w", WriteInUpdate(ui.fonts(), err.clone())))
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    assert_eq!(*err.borrow(), Some(RuntimeError::WriteDuringUpdate));
}

/// Subsetted built-in `Icon` roles in `pert-ui-runtime` must match the
/// complete unmodified `MaterialIconsOutlined-Regular.otf` byte-for-byte
/// in measured size, mask bounds and rendered pixel coverage.
#[test]
fn builtin_subset_matches_full_material_icons_for_every_role() {
    const ROLE_NAMES: &[(Icon, &str)] = &[
        (Icon::Close, "close"),
        (Icon::Settings, "settings"),
        (Icon::ChevronDown, "expand_more"),
        (Icon::ChevronUp, "expand_less"),
        (Icon::ChevronLeft, "chevron_left"),
        (Icon::ChevronRight, "chevron_right"),
        (Icon::Check, "check"),
        (Icon::Save, "save"),
        (Icon::Add, "add"),
        (Icon::Remove, "remove"),
        (Icon::MoreHorizontal, "more_horiz"),
        (Icon::MoreVertical, "more_vert"),
        (Icon::Download, "download"),
        (Icon::Link, "link"),
        (Icon::Info, "info"),
        (Icon::Warning, "warning"),
        (Icon::Error, "error"),
        (Icon::Power, "power_settings_new"),
        (Icon::Search, "search"),
        (Icon::MatchCase, "text_fields"),
        (Icon::WholeWord, "abc"),
        (Icon::Refresh, "refresh"),
        (Icon::Delete, "delete"),
        (Icon::CheckboxChecked, "check_box"),
        (Icon::CheckboxUnchecked, "check_box_outline_blank"),
        (Icon::RadioChecked, "radio_button_checked"),
        (Icon::RadioUnchecked, "radio_button_unchecked"),
        (Icon::First, "first_page"),
        (Icon::Previous, "skip_previous"),
        (Icon::Next, "skip_next"),
        (Icon::Last, "last_page"),
        (Icon::PlayArrow, "play_arrow"),
        (Icon::Pause, "pause"),
        (Icon::Stop, "stop"),
        (Icon::Record, "fiber_manual_record"),
        (Icon::Repeat, "repeat"),
        (Icon::Undo, "undo"),
        (Icon::Redo, "redo"),
        (Icon::Edit, "edit"),
        (Icon::Tune, "tune"),
        (Icon::Timer, "timer"),
        (Icon::Microphone, "mic"),
        (Icon::VolumeOn, "volume_up"),
        (Icon::VolumeOff, "volume_off"),
        (Icon::OpenInNew, "open_in_new"),
        (Icon::Folder, "folder"),
        (Icon::File, "insert_drive_file"),
        (Icon::Visibility, "visibility"),
        (Icon::VisibilityOff, "visibility_off"),
        (Icon::Back, "arrow_back"),
        (Icon::Forward, "arrow_forward"),
        (Icon::History, "history"),
        (Icon::Copy, "content_copy"),
        (Icon::Cut, "content_cut"),
        (Icon::Paste, "content_paste"),
        (Icon::Duplicate, "control_point_duplicate"),
    ];
    assert_eq!(ROLE_NAMES.len(), Icon::ALL.len());
    for role in Icon::ALL {
        assert!(
            ROLE_NAMES.iter().any(|(r, _)| r == role),
            "missing parity entry for {role:?}"
        );
    }

    struct IconRender {
        source: IconSource,
        measured: Rc<RefCell<Option<Size>>>,
    }
    impl Component for IconRender {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn measure(&self, cx: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
            let text = RichText::new().icon(self.source.clone());
            let size = cx.rich_text(&text, None, TextStyle::Body)?.size();
            *self.measured.borrow_mut() = Some(size);
            Ok(Size::new(64.0, 64.0).unwrap())
        }
        fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
            let text = RichText::new().icon(self.source.clone());
            let layout = painter.rich_text(&text, None, TextStyle::Body)?;
            layout.paint(painter, Point::ZERO, Color::WHITE)?;
            painter.icon(
                self.source.clone(),
                Rect::new(0.0, 32.0, 24.0, 24.0).unwrap(),
                Color::WHITE,
            )
        }
    }

    let render_one = |scale: f64, source: IconSource| {
        let mut ui = Runtime::with_fonts(FontSource::none());
        ui.set_viewport(Viewport::new(128.0, 128.0, scale).unwrap())
            .unwrap();
        let measured = Rc::new(RefCell::new(None));
        ui.mount_tree(Element::new(
            "icon",
            IconRender {
                source,
                measured: measured.clone(),
            },
        ))
        .unwrap();
        ui.flush(Duration::ZERO).unwrap();
        let scene = ui.paint().unwrap();
        let masks: Vec<(u32, u32, Vec<u8>)> = scene
            .masks()
            .iter()
            .map(|m| (m.width(), m.height(), m.pixels().to_vec()))
            .collect();
        let rects: Vec<[f32; 4]> = scene
            .commands()
            .iter()
            .filter_map(|c| match c {
                DrawCommand::DrawMask { rect, .. } => Some(rect.values()),
                _ => None,
            })
            .collect();
        let sz = measured.borrow().unwrap();
        ((sz.width(), sz.height()), rects, masks)
    };

    for scale in [1.0_f64, 1.25, 1.5, 2.0] {
        let mut full_ui = Runtime::with_fonts(FontSource::none());
        full_ui
            .set_viewport(Viewport::new(128.0, 128.0, scale).unwrap())
            .unwrap();
        let pack = MaterialIcons::register(&full_ui.fonts()).unwrap();

        for &(role, name) in ROLE_NAMES {
            let builtin = render_one(scale, IconSource::Standard(role));

            let full_measured = Rc::new(RefCell::new(None));
            let full_glyph = pack.icon(name).unwrap();
            let id = full_ui
                .mount_tree(Element::new(
                    "icon",
                    IconRender {
                        source: IconSource::Custom(full_glyph),
                        measured: full_measured.clone(),
                    },
                ))
                .unwrap();
            full_ui.flush(Duration::ZERO).unwrap();
            let scene = full_ui.paint().unwrap();
            full_ui.unmount(&id).unwrap();
            let full_masks: Vec<(u32, u32, Vec<u8>)> = scene
                .masks()
                .iter()
                .map(|m| (m.width(), m.height(), m.pixels().to_vec()))
                .collect();
            let full_rects: Vec<[f32; 4]> = scene
                .commands()
                .iter()
                .filter_map(|c| match c {
                    DrawCommand::DrawMask { rect, .. } => Some(rect.values()),
                    _ => None,
                })
                .collect();
            let full_sz = full_measured.borrow().unwrap();
            let full = ((full_sz.width(), full_sz.height()), full_rects, full_masks);

            assert_eq!(
                builtin.0, full.0,
                "measured size diverged for {role:?} ({name}) at scale {scale}"
            );
            assert_eq!(
                builtin.1, full.1,
                "draw bounds diverged for {role:?} ({name}) at scale {scale}"
            );
            assert_eq!(
                builtin.2, full.2,
                "rendered mask pixels diverged for {role:?} ({name}) at scale {scale}"
            );
        }
    }
}

#[test]
fn both_material_icon_packs_coexist_in_one_runtime() {
    let source = FontSource::fixed(
        FontData::from_static(pert_ui_noto::SANS),
        FontData::from_static(pert_ui_noto::SANS_MONO),
    )
    .unwrap();
    let mut ui = Runtime::with_fonts(source);
    ui.set_viewport(Viewport::new(400.0, 120.0, 1.25).unwrap())
        .unwrap();
    let fonts = ui.fonts();
    let body = fonts.default_font(FontRole::Body).unwrap();

    let icons = MaterialIcons::register(&fonts).unwrap();
    let symbols = MaterialSymbols::register(&fonts).unwrap();
    assert_ne!(icons.font(), symbols.font());
    assert_eq!(fonts.default_font(FontRole::Body).unwrap(), body);

    let mi_glyph = icons.icon("expand_circle_down").unwrap();
    let ms_glyph = symbols.icon("match_word").unwrap();
    ui.icons().set(Icon::ChevronDown, mi_glyph.clone()).unwrap();
    ui.icons().set(Icon::WholeWord, ms_glyph.clone()).unwrap();

    struct BothPacks(IconGlyph, IconGlyph);
    impl Component for BothPacks {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
            Ok(Size::new(320.0, 60.0).unwrap())
        }
        fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
            let rich = RichText::new()
                .icon(Icon::Settings)
                .gap()
                .icon(Icon::ChevronDown)
                .gap()
                .icon(Icon::WholeWord)
                .gap()
                .icon(self.0.clone())
                .gap()
                .icon(self.1.clone())
                .gap()
                .text("Coexisting icon packs");
            let layout = painter.rich_text(&rich, None, TextStyle::Body)?;
            layout.paint(painter, Point::ZERO, Color::WHITE)
        }
    }

    ui.mount_tree(Element::new("both", BothPacks(mi_glyph, ms_glyph)))
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    let scene = ui.paint().unwrap();
    assert!(!scene.masks().is_empty());
    assert!(
        scene
            .masks()
            .iter()
            .all(|m| m.pixels().iter().any(|&p| p != 0))
    );
}
