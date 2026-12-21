//! Public font identity, rich-label layout, icon overrides and retained dependencies.
use pert_ui::testing::HostIntegration;
use pert_ui::*;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};
type Result = std::result::Result<(), Box<dyn std::error::Error>>;
fn ui() -> Runtime {
    let ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(800.0, 480.0, 1.0).unwrap())
        .unwrap();
    ui
}
fn draw(ui: &mut Runtime) -> DisplayList {
    ui.flush(Duration::ZERO).unwrap();
    ui.paint().unwrap()
}
fn ink(scene: &DisplayList) -> Vec<Vec<u8>> {
    scene.masks().iter().map(|m| m.pixels().to_vec()).collect()
}
struct Probe {
    content: RichText,
    paints: Rc<Cell<usize>>,
    measures: Rc<Cell<usize>>,
    layout: RefCell<Option<TextLayout>>,
    fixed: bool,
}
impl Component for Probe {
    fn update(&mut self, _: &mut UpdateContext) -> std::result::Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        _: Constraints,
    ) -> std::result::Result<Size, RuntimeError> {
        self.measures.set(self.measures.get() + 1);
        if self.fixed {
            Ok(Size::new(200.0, 50.0)?)
        } else {
            Ok(cx.rich_text(&self.content, None, TextStyle::Body)?.size())
        }
    }
    fn arrange(
        &self,
        cx: &mut ArrangeContext<'_>,
        _: Size,
    ) -> std::result::Result<(), RuntimeError> {
        if !self.fixed {
            *self.layout.borrow_mut() = Some(cx.measurement().rich_text(
                &self.content,
                None,
                TextStyle::Body,
            )?);
        }
        Ok(())
    }
    fn paint(&self, p: &mut Painter) -> std::result::Result<(), DrawError> {
        self.paints.set(self.paints.get() + 1);
        let layout = if self.fixed {
            p.rich_text(&self.content, None, TextStyle::Body)?
        } else {
            self.layout.borrow().as_ref().unwrap().clone()
        };
        layout.paint(p, Point::ZERO, p.color(ColorRole::OnSurface))
    }
}
fn probe(content: RichText, fixed: bool) -> (Probe, Rc<Cell<usize>>, Rc<Cell<usize>>) {
    let paints = Rc::new(Cell::new(0));
    let measures = Rc::new(Cell::new(0));
    (
        Probe {
            content,
            paints: paints.clone(),
            measures: measures.clone(),
            layout: RefCell::new(None),
            fixed,
        },
        paints,
        measures,
    )
}
#[test]
fn registration_is_local_atomic_and_does_not_schedule_unused_fonts() -> Result {
    let mut ui = ui();
    let fonts = ui.fonts();
    ui.mount_tree(Element::new("label", Label::new("Ready")))?;
    draw(&mut ui);
    let body = fonts.default_font(FontRole::Body)?;
    assert_eq!(
        fonts.register(FontData::from_owned(vec![0; 30])),
        Err(RuntimeError::Font(FontError::InvalidData))
    );
    assert_eq!(
        fonts.register(FontData::from_owned(vec![0; FontData::MAX_BYTES + 1])),
        Err(RuntimeError::Font(FontError::TooLarge))
    );
    assert_eq!(
        fonts.register(FontData::from_owned(vec![0; FontData::MAX_BYTES])),
        Err(RuntimeError::Font(FontError::InvalidData)),
        "data at the limit passes the size check and is then parsed"
    );
    assert_eq!(fonts.default_font(FontRole::Body)?, body);
    let one = fonts.register(FontData::from_static(pert_ui_noto::SANS_MONO))?;
    let two = fonts.register(FontData::from_static(pert_ui_noto::SANS_MONO))?;
    assert_ne!(one, two);
    assert!(!ui.needs_paint());
    let other = crate::support::noto_runtime().fonts();
    assert_eq!(
        other.default_font(FontRole::Body),
        Err(RuntimeError::Closed)
    );
    let other_ui = crate::support::noto_runtime();
    let foreign = other_ui.fonts().default_font(FontRole::Body)?;
    assert_eq!(
        fonts.set_default(FontRole::Body, foreign),
        Err(RuntimeError::Font(FontError::ForeignFont))
    );
    assert_eq!(
        fonts.icon_glyph(one, '\u{10ffff}'),
        Err(RuntimeError::Font(FontError::MissingGlyph('\u{10ffff}')))
    );
    let material_icons = pert_ui_material_icons::MaterialIcons::register(&fonts)?;
    assert_eq!(
        material_icons.icon("absent_name"),
        Err(RuntimeError::Font(FontError::UnknownIcon(
            "absent_name".into()
        )))
    );
    let _glyph = material_icons.icon("folder_open")?;
    let icons = ui.icons();
    drop(ui);
    assert_eq!(
        fonts.default_font(FontRole::Body),
        Err(RuntimeError::Closed)
    );
    assert_eq!(icons.reset(Icon::Close), Err(RuntimeError::Closed));
    Ok(())
}
#[test]
fn defaults_invalidate_only_role_readers_and_heading_inherits_body() -> Result {
    let mut ui = ui();
    let fonts = ui.fonts();
    let original = fonts.default_font(FontRole::Body)?;
    let mono = fonts.register(FontData::from_static(pert_ui_noto::SANS_MONO))?;
    let mono_family = FontFamilyId::from(mono.clone());
    let (body, bp, bm) = probe("iiii WWWW".into(), false);
    let (explicit, ep, em) = probe(
        RichText::new().span(TextSpan::new("iiii WWWW").font_family(original.clone())),
        false,
    );
    let (fixed, fp, fm) = probe("iiii WWWW".into(), true);
    ui.mount_tree(Element::new(
        "root",
        Column::new([
            Element::new("body", body),
            Element::new("explicit", explicit),
            Element::new("fixed", fixed),
        ]),
    ))?;
    draw(&mut ui);
    let before = (bm.get(), em.get(), fm.get());
    fonts.set_default(FontRole::Body, mono)?;
    assert_eq!(fonts.default_font(FontRole::Heading)?, mono_family);
    draw(&mut ui);
    assert!(bm.get() > before.0);
    assert_eq!(em.get(), before.1);
    assert_eq!(fm.get(), before.2);
    assert_eq!((bp.get(), ep.get(), fp.get()), (2, 1, 2));
    fonts.set_default(FontRole::Heading, original.clone())?;
    draw(&mut ui);
    fonts.reset_default(FontRole::Body)?;
    draw(&mut ui);
    assert_eq!(fonts.default_font(FontRole::Heading)?, original);
    fonts.reset_default(FontRole::Heading)?;
    assert!(!ui.needs_paint());
    Ok(())
}
#[test]
fn hidden_readers_defer_font_work_and_unmount_removes_subscriptions() -> Result {
    let mut ui = ui();
    let fonts = ui.fonts();
    let (component, paints, measures) = probe("Hidden label".into(), false);
    let id = ui.mount_tree(Element::new("label", component))?;
    draw(&mut ui);
    ui.set_visible(&id, false)?;
    draw(&mut ui);
    let count = measures.get();
    let mono = fonts.default_font(FontRole::Monospace)?;
    fonts.set_default(FontRole::Body, mono)?;
    assert_eq!(ui.flush(Duration::ZERO)?.components_updated, 0);
    assert!(!ui.needs_paint());
    assert_eq!(measures.get(), count);
    ui.set_visible(&id, true)?;
    draw(&mut ui);
    assert!(measures.get() > count);
    assert_eq!(paints.get(), 2);
    ui.unmount(&id)?;
    draw(&mut ui);
    fonts.reset_default(FontRole::Body)?;
    assert!(!ui.needs_paint());
    assert!(ui.next_deadline().is_none());
    Ok(())
}
#[test]
fn colored_mixed_fonts_share_geometry_and_palette_changes_reuse_coverage() -> Result {
    let mut ui = ui();
    let fonts = ui.fonts();
    let mono = fonts.default_font(FontRole::Monospace)?;
    let content = RichText::new()
        .icon(Icon::Settings)
        .gap()
        .text("Settings ")
        .span(
            TextSpan::new("123")
                .font_family(mono)
                .color_role(ColorRole::Warning),
        )
        .text(" e\u{301} אבג");
    let (component, paints, measures) = probe(content, false);
    ui.mount_tree(Element::new("label", component))?;
    let first = draw(&mut ui);
    let measured = measures.get();
    assert!(first.masks().len() >= 2);
    assert!(
        first
            .masks()
            .iter()
            .all(|m| m.pixels().iter().any(|p| *p != 0))
    );
    ui.theme()
        .set_color(ThemeMode::Dark, ColorRole::Warning, Color::ACCENT)?;
    let second = draw(&mut ui);
    assert_eq!(measures.get(), measured);
    assert_eq!(paints.get(), 2);
    for (a, b) in first.masks().iter().zip(second.masks()) {
        assert_eq!(a.pixels().as_ptr(), b.pixels().as_ptr());
    }
    assert_ne!(first.commands(), second.commands());
    Ok(())
}
#[test]
fn icon_sets_are_atomic_and_selects_follow_shared_overrides() -> Result {
    let mut ui = ui();
    let fonts = ui.fonts();
    let icons = ui.icons();
    let select = Select::new(
        &ui,
        ui.signal(0),
        [Choice::new(0, "First"), Choice::new(1, "Second")],
    )?;
    ui.mount_tree(Element::new("select", select))?;
    let before = draw(&mut ui);
    let material_icons = pert_ui_material_icons::MaterialIcons::register(&fonts)?;
    let glyph = material_icons.icon("close")?;
    icons.set(Icon::ChevronDown, glyph.clone())?;
    let changed = draw(&mut ui);
    assert_ne!(ink(&before), ink(&changed));
    assert_eq!(
        icons.set_overrides([(Icon::Close, glyph.clone()), (Icon::Close, glyph.clone())]),
        Err(RuntimeError::Font(FontError::DuplicateIcon))
    );
    assert!(!ui.needs_paint());
    let other = crate::support::noto_runtime();
    let other_icons = pert_ui_material_icons::MaterialIcons::register(&other.fonts())?;
    let foreign = other_icons.icon("add")?;
    assert_eq!(
        icons.set_overrides([(Icon::ChevronDown, glyph), (Icon::Close, foreign)]),
        Err(RuntimeError::Font(FontError::ForeignFont))
    );
    assert!(!ui.needs_paint());
    icons.set_overrides([])?;
    assert_eq!(ink(&before), ink(&draw(&mut ui)));
    Ok(())
}
#[test]
fn changing_rich_tab_metadata_keeps_identity_and_font_changes_refresh_titles() -> Result {
    let mut ui = ui();
    let fonts = ui.fonts();
    let tab = |icon| {
        Tab::new(
            "a",
            "Title WWW iii",
            Element::new("body", Label::new("Content")),
        )
        .leading_icon(icon)
        .into_element()
    };
    let tabs =
        ui.mount_tree(Element::new("tabs", Tabs::new([])).children([tab(Icon::Settings)]))?;
    let first = draw(&mut ui);
    let id = ui.children(&tabs)?[0].clone();
    ui.reconcile_children(&tabs, vec![tab(Icon::Save)])?;
    let second = draw(&mut ui);
    assert_eq!(ui.children(&tabs)?[0], id);
    assert_ne!(ink(&first), ink(&second));
    fonts.set_default(FontRole::Body, fonts.default_font(FontRole::Monospace)?)?;
    assert_ne!(ink(&second), ink(&draw(&mut ui)));
    Ok(())
}
#[test]
fn rich_binding_recollects_dependencies_and_bound_labels_keep_icons() -> Result {
    let mut ui = ui();
    let content = ui.signal(RichText::new().icon(Icon::Close));
    let original = ui.mount_tree(Element::new("label", Label::new(content.read_only())))?;
    draw(&mut ui);
    content.set(RichText::new().icon(Icon::Save))?;
    draw(&mut ui);
    let material_icons = pert_ui_material_icons::MaterialIcons::register(&ui.fonts())?;
    ui.icons().set(Icon::Close, material_icons.icon("add")?)?;
    assert!(!ui.needs_paint());
    ui.icons().set(Icon::Save, material_icons.icon("add")?)?;
    assert!(ui.flush(Duration::ZERO)?.components_updated > 0);
    ui.paint()?;
    ui.unmount(&original)?;
    draw(&mut ui);
    let text = ui.signal("Before".to_owned());
    let id = ui.mount_tree(Element::new(
        "bound",
        Label::new(text.read_only()).leading_icon(Icon::Settings),
    ))?;
    draw(&mut ui);
    text.set("After".into())?;
    draw(&mut ui);
    ui.icons()
        .set(Icon::Settings, material_icons.icon("save")?)?;
    assert!(ui.flush(Duration::ZERO)?.components_updated > 0);
    ui.paint()?;
    ui.unmount(&id)?;
    Ok(())
}
#[test]
fn invalid_rich_text_is_rejected_without_panics() -> Result {
    for (content, error) in [
        (
            RichText::new().text("x".repeat(TextEditError::MAX_TEXT_BYTES + 1)),
            RuntimeError::TextEdit(TextEditError::TooLarge),
        ),
        (
            (0..=RichText::MAX_SEGMENTS).fold(RichText::new(), |t, _| t.text("")),
            RuntimeError::Text(TextError::TooLarge(TextLimit::Segments)),
        ),
        (
            RichText::new().span(TextSpan::new("x").size(Length::new(0.0)?)),
            RuntimeError::Text(TextError::Geometry),
        ),
        (
            RichText::new()
                .icon(Icon::Add)
                .span(TextSpan::new("").size(Length::new(0.0)?)),
            RuntimeError::Text(TextError::Geometry),
        ),
    ] {
        let mut ui = ui();
        ui.mount_tree(Element::new("bad", Label::new(content)))?;
        // Size limits are refused by the label without failing the flush;
        // other errors fail it.
        if matches!(
            error,
            RuntimeError::TextEdit(TextEditError::TooLarge)
                | RuntimeError::Text(TextError::TooLarge(_))
        ) {
            ui.flush(Duration::ZERO)?;
            let bad = ui
                .inspect()
                .components
                .into_iter()
                .find(|c| c.key == "bad")
                .ok_or("mounted")?;
            assert_eq!(
                bad.details.properties.get("text_error"),
                Some(&InspectValue::Text(error.to_string()))
            );
        } else {
            assert_eq!(ui.flush(Duration::ZERO), Err(error));
        }
    }
    let mut most = ui();
    most.mount_tree(Element::new(
        "most",
        Label::new((0..RichText::MAX_SEGMENTS).fold(RichText::new(), |t, _| t.text(""))),
    ))?;
    most.flush(Duration::ZERO)?;
    let foreign_ui = crate::support::noto_runtime();
    let foreign = foreign_ui.fonts().default_font(FontRole::Body)?;
    let mut ui = ui();
    ui.mount_tree(Element::new(
        "bad",
        Label::new(RichText::new().span(TextSpan::new("x").font_family(foreign))),
    ))?;
    assert_eq!(
        ui.flush(Duration::ZERO),
        Err(RuntimeError::Font(FontError::ForeignFont))
    );
    Ok(())
}

#[test]
fn label_decorations_participate_in_preferred_size_and_scale() -> Result {
    for scale in [1.0, 1.25, 2.0] {
        let mut ui = ui();
        ui.set_viewport(Viewport::new(800.0, 480.0, scale)?)?;
        let root = ui.mount_tree(Element::new(
            "row",
            Row::new([
                Element::new("plain", Label::new("Text")),
                Element::new(
                    "decorated",
                    Label::new("Text")
                        .leading_icon(Icon::Settings)
                        .trailing_icon(Icon::Save),
                ),
                Element::new(
                    "rich",
                    Label::new(
                        RichText::from("Text")
                            .leading_icon(Icon::Settings)
                            .trailing_icon(Icon::Save),
                    ),
                ),
            ]),
        ))?;
        draw(&mut ui);
        let children = ui.children(&root)?;
        let plain = ui.bounds(&children[0])?.unwrap().values();
        let decorated = ui.bounds(&children[1])?.unwrap().values();
        let rich = ui.bounds(&children[2])?.unwrap().values();
        assert!(decorated[2] > plain[2] + 20.0);
        assert_eq!(&decorated[2..], &rich[2..]);
        assert!(ui.validation_report().issues.is_empty());
    }
    Ok(())
}

#[test]
fn icon_override_iteration_can_use_font_api_and_closed_runtime_stays_closed() -> Result {
    let mut ui = Some(ui());
    let icons = ui.as_ref().unwrap().icons();
    let material_icons =
        pert_ui_material_icons::MaterialIcons::register(&ui.as_ref().unwrap().fonts())?;
    // Iterators are application code; evaluating one must not hold the text borrow.
    icons.set_overrides(std::iter::once_with(|| {
        (Icon::Close, material_icons.icon("close").unwrap())
    }))?;
    let glyph = material_icons.icon("save")?;
    let closing = std::iter::once_with(|| {
        drop(ui.take());
        (Icon::Save, glyph)
    });
    assert_eq!(icons.set_overrides(closing), Err(RuntimeError::Closed));
    Ok(())
}

#[test]
fn icon_only_tabs_preserve_names_and_unnamed_tabs_are_rejected() -> Result {
    let content = || Element::new("body", Label::new("Content"));
    let tab = Tab::new("close", "Close", content())
        .rich_title(RichText::new().icon(Icon::Close))
        .into_element();
    assert_eq!(tab.label(), Some("Close"));
    let mut runtime = ui();
    runtime.mount_tree(Element::new("tabs", Tabs::new([])).children([tab]))?;
    draw(&mut runtime);
    for name in ["", "  "] {
        let mut runtime = ui();
        // Described with its tabs, the strip is checked before it mounts.
        assert_eq!(
            runtime
                .mount_tree(Element::new(
                    "tabs",
                    Tabs::new([Tab::new("unnamed", name, content())
                        .rich_title(RichText::new().icon(Icon::Close))]),
                ))
                .err(),
            Some(RuntimeError::Layout(LayoutError::BlankLabel))
        );
        // A raw child is only seen by the update that reads it.
        let tab = Tab::new("unnamed", name, content())
            .rich_title(RichText::new().icon(Icon::Close))
            .into_element();
        runtime.mount_tree(Element::new("tabs", Tabs::new([])).children([tab]))?;
        assert_eq!(
            runtime.flush(Duration::ZERO),
            Err(RuntimeError::Layout(LayoutError::BlankLabel))
        );
    }
    Ok(())
}

#[test]
fn tab_and_section_icon_slots_replace_and_survive_rich_titles() {
    let content = || Element::new("body", Label::new("Content"));
    let tab = Tab::new("mix", "Mix", content())
        .leading_icon(Icon::Settings)
        .leading_icon(Icon::Folder)
        .into_element();
    assert_eq!(tab.label(), Some("Mix"));
    assert_eq!(
        tab.rich_label(),
        Some(&RichText::from("Mix").leading_icon(Icon::Folder))
    );
    let styled = Tab::new("mix", "Mix", content())
        .leading_icon(Icon::Folder)
        .rich_title(RichText::new().text("Mixer").icon(Icon::Close))
        .into_element();
    assert_eq!(styled.label(), Some("Mixer"));
    assert_eq!(
        styled.rich_label(),
        Some(
            &RichText::new()
                .text("Mixer")
                .icon(Icon::Close)
                .leading_icon(Icon::Folder)
        )
    );
    let section = Section::new("general", "General", content())
        .rich_title(RichText::from("General settings"))
        .leading_icon(Icon::Settings)
        .leading_icon(Icon::Folder)
        .into_element();
    assert_eq!(section.label(), Some("General settings"));
    assert_eq!(
        section.rich_label(),
        Some(&RichText::from("General settings").leading_icon(Icon::Folder))
    );
}

struct SizedIcon {
    side: Rc<Cell<f32>>,
}
impl Component for SizedIcon {
    fn update(&mut self, _: &mut UpdateContext) -> std::result::Result<(), RuntimeError> {
        Ok(())
    }
    fn paint(&self, painter: &mut Painter) -> std::result::Result<(), DrawError> {
        painter.icon(
            Icon::Settings,
            Rect::new(0.0, 0.0, self.side.get(), self.side.get())?,
            Color::ACCENT,
        )
    }
}
#[test]
fn standalone_icons_share_resize_buckets_and_paint_above_text_size_limit() -> Result {
    let mut runtime = ui();
    runtime.set_viewport(Viewport::new(800.0, 480.0, 2.0)?)?;
    let side = Rc::new(Cell::new(17.0));
    let id = runtime.mount_tree(Element::new("icon", SizedIcon { side: side.clone() }))?;
    let small = draw(&mut runtime);
    assert!(!small.masks().is_empty());
    for size in [18.0, 25.0, 31.0] {
        side.set(size);
        runtime.invalidate(&id, Invalidation::Paint)?;
        let resized = draw(&mut runtime);
        assert_eq!(
            small.masks()[0].pixels().as_ptr(),
            resized.masks()[0].pixels().as_ptr()
        );
        assert_ne!(small.commands(), resized.commands());
    }
    side.set(160.0);
    runtime.invalidate(&id, Invalidation::Paint)?;
    let large = draw(&mut runtime);
    assert!(!large.masks().is_empty());
    assert!(large.masks()[0].width() <= 512);
    assert!(runtime.flush(Duration::ZERO)?.components_updated == 0);
    assert!(!runtime.needs_paint());
    Ok(())
}

#[test]
fn default_button_and_tab_heights_do_not_depend_on_icons_across_densities() -> Result {
    let mut ui = ui();
    let root = ui.mount_tree(Element::new(
        "controls",
        Column::new([
            Element::new(
                "buttons",
                Row::new([
                    Element::new("text", Button::new("Action", |_| Ok(()))),
                    Element::new("icon", Button::icon(Icon::Add, "Add", |_| Ok(()))),
                    Element::new(
                        "leading",
                        Button::new("Action", |_| Ok(())).leading_icon(Icon::Settings),
                    ),
                    Element::new(
                        "trailing",
                        Button::new("Action", |_| Ok(())).trailing_icon(Icon::Settings),
                    ),
                ]),
            ),
            Element::new(
                "plain-tabs",
                Tabs::new([Tab::new(
                    "plain",
                    "Title",
                    Element::new("body", Label::new("Body")),
                )]),
            ),
            Element::new(
                "icon-tabs",
                Tabs::new([
                    Tab::new("icon", "Title", Element::new("body", Label::new("Body")))
                        .leading_icon(Icon::Settings),
                ]),
            ),
        ]),
    ))?;
    for scale in [1.0, 1.25, 2.0] {
        ui.set_viewport(Viewport::new(800.0, 480.0, scale)?)?;
        for density in [Density::Compact, Density::Standard, Density::Comfortable] {
            ui.theme().set_density(density)?;
            ui.flush(Duration::ZERO)?;
            let rows = ui.children(&root)?;
            let heights = ui
                .children(&rows[0])?
                .iter()
                .map(|id| ui.bounds(id).unwrap().unwrap().height())
                .collect::<Vec<_>>();
            assert!(
                heights.iter().all(|h| *h == heights[0]),
                "{density:?}: {heights:?}"
            );
            assert_eq!(
                ui.bounds(&rows[1])?.unwrap().height(),
                ui.bounds(&rows[2])?.unwrap().height(),
                "{density:?}"
            );
        }
    }
    Ok(())
}

/// Records the font family its style resolves to in each layout pass, and shapes no text.
struct FontReader(Rc<RefCell<Vec<FontFamilyId>>>);
impl Component for FontReader {
    fn update(&mut self, _: &mut UpdateContext) -> std::result::Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(
        &self,
        _: &MeasureContext<'_>,
        _: Constraints,
    ) -> std::result::Result<Size, RuntimeError> {
        Ok(Size::new(10.0, 10.0)?)
    }
    fn arrange(
        &self,
        cx: &mut ArrangeContext<'_>,
        _: Size,
    ) -> std::result::Result<(), RuntimeError> {
        let font = cx.measurement().font(TextStyle::Heading)?;
        self.0.borrow_mut().push(font);
        Ok(())
    }
    fn paint(&self, _: &mut Painter) -> std::result::Result<(), DrawError> {
        Ok(())
    }
}
#[test]
fn reading_a_styles_font_subscribes_the_layout_to_its_role() -> Result {
    let mut ui = ui();
    let fonts = ui.fonts();
    let body = fonts.default_font(FontRole::Body)?;
    let mono = fonts.default_font(FontRole::Monospace)?;
    let seen = Rc::new(RefCell::new(Vec::new()));
    ui.mount_tree(Element::new("reader", FontReader(seen.clone())))?;
    draw(&mut ui);
    assert_eq!(seen.take(), std::slice::from_ref(&body));
    // Another role's change does not arrange it again.
    fonts.set_default(FontRole::Monospace, body)?;
    draw(&mut ui);
    assert!(seen.borrow().is_empty());
    // Heading follows Body until it is overridden.
    fonts.set_default(FontRole::Body, mono.clone())?;
    draw(&mut ui);
    assert_eq!(seen.take(), [mono]);
    Ok(())
}

#[test]
fn role_changes_and_resets_with_live_default_font_bindings_under_none_source() -> Result {
    let ui = Runtime::with_fonts(FontSource::none());
    let fonts = ui.fonts();
    let body_binding = fonts.default_font_binding(FontRole::Body)?;
    let heading_binding = fonts.default_font_binding(FontRole::Heading)?;
    let mono_binding = fonts.default_font_binding(FontRole::Monospace)?;
    assert_eq!(body_binding.get()?, None);
    assert_eq!(heading_binding.get()?, None);
    assert_eq!(mono_binding.get()?, None);
    for role in [FontRole::Body, FontRole::Heading, FontRole::Monospace] {
        assert_eq!(
            fonts.default_font(role),
            Err(RuntimeError::Text(TextError::NoFont))
        );
    }

    let sans = fonts.register(FontData::from_static(pert_ui_noto::SANS))?;
    let mono = fonts.register(FontData::from_static(pert_ui_noto::SANS_MONO))?;
    let sans_family = FontFamilyId::from(sans.clone());
    let mono_family = FontFamilyId::from(mono.clone());

    // Setting Body updates both Body and inherited Heading bindings atomically.
    fonts.set_default(FontRole::Body, sans)?;
    assert_eq!(fonts.default_font(FontRole::Body)?, sans_family);
    assert_eq!(fonts.default_font(FontRole::Heading)?, sans_family);
    assert_eq!(body_binding.get()?, Some(sans_family.clone()));
    assert_eq!(heading_binding.get()?, Some(sans_family.clone()));
    assert_eq!(mono_binding.get()?, None);

    // Overriding Heading leaves Body unchanged; resetting Heading restores inheritance.
    fonts.set_default(FontRole::Heading, mono)?;
    assert_eq!(heading_binding.get()?, Some(mono_family));
    assert_eq!(body_binding.get()?, Some(sans_family.clone()));
    fonts.reset_default(FontRole::Heading)?;
    assert_eq!(heading_binding.get()?, Some(sans_family.clone()));

    // A foreign font error leaves both registry and live bindings untouched.
    let foreign_ui = crate::support::noto_runtime();
    let foreign = foreign_ui.fonts().default_font(FontRole::Body)?;
    assert_eq!(
        fonts.set_default(FontRole::Body, foreign),
        Err(RuntimeError::Font(FontError::ForeignFont))
    );
    assert_eq!(fonts.default_font(FontRole::Body)?, sans_family);
    assert_eq!(body_binding.get()?, Some(sans_family.clone()));
    assert_eq!(heading_binding.get()?, Some(sans_family));

    // Resetting Body under an empty source returns both Body and Heading to None.
    fonts.reset_default(FontRole::Body)?;
    assert_eq!(body_binding.get()?, None);
    assert_eq!(heading_binding.get()?, None);
    assert_eq!(
        fonts.default_font(FontRole::Body),
        Err(RuntimeError::Text(TextError::NoFont))
    );
    assert_eq!(
        fonts.default_font(FontRole::Heading),
        Err(RuntimeError::Text(TextError::NoFont))
    );
    Ok(())
}

#[test]
fn icon_only_content_and_painter_icon_draw_without_text_roles() -> Result {
    struct IconCanvas;
    impl Component for IconCanvas {
        fn update(&mut self, _: &mut UpdateContext) -> std::result::Result<(), RuntimeError> {
            Ok(())
        }
        fn measure(
            &self,
            _: &MeasureContext<'_>,
            _: Constraints,
        ) -> std::result::Result<Size, RuntimeError> {
            Ok(Size::new(32.0, 32.0)?)
        }
        fn paint(&self, painter: &mut Painter) -> std::result::Result<(), DrawError> {
            painter.icon(
                Icon::Check,
                Rect::new(4.0, 4.0, 24.0, 24.0)?,
                painter.color(ColorRole::Primary),
            )
        }
    }

    let mut ui = Runtime::with_fonts(FontSource::none());
    ui.set_viewport(Viewport::new(320.0, 120.0, 1.0)?)?;
    ui.mount_tree(Element::new(
        "root",
        Row::new([
            Element::new("painter_icon", IconCanvas),
            Element::new("rich_icon", Label::new(RichText::new().icon(Icon::Search))),
        ]),
    ))?;
    let scene = draw(&mut ui);
    assert!(
        scene
            .commands()
            .iter()
            .filter(|cmd| matches!(cmd, DrawCommand::DrawMask { .. }))
            .count()
            >= 2
    );
    Ok(())
}

#[test]
fn two_runtimes_with_different_font_sources_and_multiple_windows() -> Result {
    let normal_source = FontSource::fixed(
        FontData::from_static(pert_ui_noto::SANS),
        FontData::from_static(pert_ui_noto::SANS_MONO),
    )?;
    let swapped_source = FontSource::fixed(
        FontData::from_static(pert_ui_noto::SANS_MONO),
        FontData::from_static(pert_ui_noto::SANS),
    )?;

    let width_of = |runtime: &Runtime, key: &str| {
        runtime
            .inspect()
            .components
            .iter()
            .find(|c| c.key == key)
            .and_then(|c| c.details.box_model.border_box)
            .expect("label laid out")[2]
    };

    let mut normal = Runtime::with_fonts(normal_source);
    let mut swapped = Runtime::with_fonts(swapped_source);
    normal.set_viewport(Viewport::new(400.0, 120.0, 1.0)?)?;
    swapped.set_viewport(Viewport::new(400.0, 120.0, 1.0)?)?;
    normal.mount_tree(Element::new(
        "row",
        Row::new([Element::new("sample", Label::new("iiiii"))]),
    ))?;
    let root = swapped.mount_tree(Element::new(
        "column",
        Column::new([
            Element::new(
                "row",
                Row::new([Element::new("sample", Label::new("iiiii"))]),
            ),
            Element::new(
                "detached_view",
                View::new(Element::new(
                    "detached_row",
                    Row::new([Element::new("detached_sample", Label::new("iiiii"))]),
                )),
            ),
        ]),
    ))?;
    let _ = draw(&mut normal);
    let _ = draw(&mut swapped);
    let normal_width = width_of(&normal, "sample");
    let swapped_width = width_of(&swapped, "sample");
    assert!(swapped_width > normal_width);

    // Identities stay isolated between the two runtimes.
    let from_normal = normal.fonts().default_font(FontRole::Body)?;
    assert_eq!(
        swapped.fonts().set_default(FontRole::Body, from_normal),
        Err(RuntimeError::Font(FontError::ForeignFont))
    );

    // Multiple windows in one runtime share its configured FontSource and
    // invalidate together when a role default changes.
    let view = swapped.children(&root)?[1].clone();
    let prepared = swapped.prepare_detach(&view, NativeWindowOptions::new("Detached")?)?;
    let detached = swapped.commit_detach(prepared)?;
    swapped.select_window(&detached)?;
    swapped.set_viewport(Viewport::new(300.0, 100.0, 1.0)?)?;
    let _ = draw(&mut swapped);
    let detached_before = width_of(&swapped, "detached_sample");
    assert_eq!(detached_before, swapped_width);

    let sans = swapped.fonts().default_font(FontRole::Monospace)?;
    swapped.fonts().set_default(FontRole::Body, sans)?;
    let primary = swapped.primary_window();
    swapped.select_window(&primary)?;
    swapped.flush_windows(Duration::ZERO)?;
    let primary_after = width_of(&swapped, "sample");
    swapped.select_window(&detached)?;
    let detached_after = width_of(&swapped, "detached_sample");
    assert_eq!(primary_after, normal_width);
    assert_eq!(detached_after, normal_width);
    Ok(())
}

#[test]
fn multi_face_family_registration_is_atomic_isolated_and_preserves_exact_icons() -> Result {
    use crate::support::font::boxes_styled;

    let mut runtime = ui();
    let fonts = runtime.fonts();
    runtime.mount_tree(Element::new("label", Label::new("Sample")))?;
    let before_scene = draw(&mut runtime);
    let body_before = fonts.default_font(FontRole::Body)?;
    let heading_before = fonts.default_font(FontRole::Heading)?;
    let mono_before = fonts.default_font(FontRole::Monospace)?;

    let regular = boxes_styled(|_| 500, |_| 0, 400, 5, false);
    let bold = boxes_styled(|_| 700, |_| 0, 700, 5, false);
    let italic = boxes_styled(|_| 550, |_| 0, 400, 5, true);
    let duplicate = boxes_styled(|_| 600, |_| 0, 400, 5, false);

    assert_eq!(
        fonts.register_family([]),
        Err(RuntimeError::Font(FontError::EmptyFamily))
    );
    assert_eq!(
        fonts.register_family([regular.clone(), bold.clone(), duplicate]),
        Err(RuntimeError::Font(FontError::DuplicateFace {
            first: 0,
            second: 2
        }))
    );
    assert_eq!(
        fonts.register_family([
            regular.clone(),
            bold.clone(),
            FontData::from_owned(b"not a font".to_vec())
        ]),
        Err(RuntimeError::Font(FontError::InvalidData))
    );

    // Valid registration changes neither defaults, fallback nor schedules paint.
    let family = fonts.register_family([regular.clone(), bold.clone(), italic])?;
    assert_eq!(fonts.default_font(FontRole::Body)?, body_before);
    assert_eq!(fonts.default_font(FontRole::Heading)?, heading_before);
    assert_eq!(fonts.default_font(FontRole::Monospace)?, mono_before);
    assert!(!runtime.needs_paint());
    assert_eq!(ink(&before_scene), ink(&draw(&mut runtime)));

    // Exact-face `FontId` converts to single-face `FontFamilyId`, works in
    // `icon_glyph` with no fallback, and stays distinct from multi-face families.
    let exact = fonts.register(regular)?;
    assert_ne!(FontFamilyId::from(exact.clone()), family);
    assert!(fonts.icon_glyph(exact.clone(), 'A').is_ok());
    assert_eq!(
        fonts.icon_glyph(exact.clone(), 'Ω'),
        Err(RuntimeError::Font(FontError::MissingGlyph('Ω')))
    );

    // Foreign FontFamilyId and FontId are rejected in both set_default and spans.
    let other_ui = crate::support::noto_runtime();
    let foreign_family = other_ui.fonts().register_family([bold.clone()])?;
    let foreign_face = other_ui.fonts().register(bold)?;
    assert_eq!(
        fonts.set_default(FontRole::Body, foreign_family.clone()),
        Err(RuntimeError::Font(FontError::ForeignFont))
    );
    assert_eq!(
        fonts.set_default(FontRole::Body, foreign_face.clone()),
        Err(RuntimeError::Font(FontError::ForeignFont))
    );
    for bad in [
        RichText::new().span(TextSpan::new("x").font_family(foreign_family)),
        RichText::new().span(TextSpan::new("x").font(foreign_face)),
    ] {
        let mut check = ui();
        check.mount_tree(Element::new("bad", Label::new(bad)))?;
        assert_eq!(
            check.flush(Duration::ZERO),
            Err(RuntimeError::Font(FontError::ForeignFont))
        );
    }

    // Explicit FontFamilyId works under FontSource::none() without default roles.
    let mut empty = Runtime::with_fonts(FontSource::none());
    empty.set_viewport(Viewport::new(300.0, 100.0, 1.0)?)?;
    let empty_family =
        empty
            .fonts()
            .register_family([boxes_styled(|_| 500, |_| 0, 400, 5, false)])?;
    empty.mount_tree(Element::new(
        "explicit",
        Label::new(RichText::new().span(TextSpan::new("Hello").font_family(empty_family))),
    ))?;
    assert!(!draw(&mut empty).masks().is_empty());

    // Iterators passed to register_family may call font APIs or drop the runtime.
    let mut live = Some(ui());
    let live_fonts = live.as_ref().unwrap().fonts();
    let _ = live_fonts.register_family(std::iter::once_with(|| {
        let _ = live_fonts.default_font(FontRole::Body).unwrap();
        boxes_styled(|_| 500, |_| 0, 400, 5, false)
    }))?;
    assert_eq!(
        live_fonts.register_family(std::iter::once_with(|| {
            drop(live.take());
            boxes_styled(|_| 500, |_| 0, 400, 5, false)
        })),
        Err(RuntimeError::Closed)
    );
    Ok(())
}

#[test]
fn multi_face_family_works_with_ellipsized_labels_text_fields_and_fixed_families() -> Result {
    use crate::support::font::boxes_styled;

    let narrow_regular = boxes_styled(|_| 350, |_| 0, 400, 5, false);
    let narrow_bold = boxes_styled(|_| 400, |_| 0, 700, 5, false);
    let wide_regular = boxes_styled(|_| 950, |_| 0, 400, 5, false);
    let wide_bold = boxes_styled(|_| 1000, |_| 0, 700, 5, false);
    let mono = FontData::from_static(pert_ui_noto::SANS_MONO);

    let source = FontSource::fixed_families([narrow_regular, narrow_bold], [mono])?;
    let mut runtime = Runtime::with_fonts(source);
    runtime.set_viewport(Viewport::new(120.0, 200.0, 1.0)?)?;
    let field_value = runtime.signal("aaaa".to_owned());
    let text = "aaaaaaaaaaaaaaaaaaaa";
    let root = runtime.mount_tree(Element::new(
        "root",
        Column::new([
            Element::new("label", Label::new(text).overflow(TextOverflow::Ellipsis)),
            Element::new("field", TextField::new(field_value.clone())),
        ]),
    ))?;
    let first_scene = draw(&mut runtime);
    let label_id = runtime.find(&root, &["label"])?.ok_or("label")?;
    let field_id = runtime.find(&root, &["field"])?.ok_or("field")?;
    let shown_text = |runtime: &Runtime| -> Option<String> {
        runtime
            .inspect()
            .components
            .into_iter()
            .find(|c| c.key == "label")
            .and_then(|c| match c.details.properties.get("shown") {
                Some(InspectValue::Text(t)) => Some(t.clone()),
                _ => None,
            })
    };
    let narrow_shown = shown_text(&runtime);
    assert!(runtime.bounds(&label_id)?.ok_or("label bounds")?.width() <= 120.0);
    assert!(runtime.validation_report().issues.is_empty());

    // Switch Body default to a wider multi-face family: both ellipsized label
    // and text field update cleanly, and the label truncates earlier.
    let wide_family = runtime.fonts().register_family([wide_regular, wide_bold])?;
    runtime.fonts().set_default(FontRole::Body, wide_family)?;
    let second_scene = draw(&mut runtime);
    assert_ne!(ink(&first_scene), ink(&second_scene));
    let wide_shown = shown_text(&runtime).ok_or("wide family truncates label")?;
    if let Some(narrow_shown) = narrow_shown {
        assert!(wide_shown.len() < narrow_shown.len());
    }
    assert!(runtime.bounds(&label_id)?.ok_or("label bounds")?.width() <= 120.0);
    assert!(runtime.validation_report().issues.is_empty());

    // Typing into the TextField with the multi-face family active commits cleanly.
    let mut driver = pert_ui::testing::Driver::new(&mut runtime);
    driver.click(&field_id)?;
    driver.type_text("b")?;
    assert_eq!(field_value.get()?, "aaaab");
    assert!(runtime.validation_report().issues.is_empty());
    Ok(())
}

#[test]
fn non_noto_font_source_supports_plain_rich_ellipsis_paragraph_editing_and_rendering() -> Result {
    use crate::support::font::{boxes_styled, curved};

    let body = curved(|c| match c {
        'i' | 'l' => 320,
        'W' | 'M' => 840,
        _ => 560,
    });
    let mono = boxes_styled(|_| 600, |_| 0, 400, 5, false);
    let source = FontSource::fixed(body, mono)?;

    let mut runtime = Runtime::with_fonts(source);
    runtime.set_viewport(Viewport::new(360.0, 260.0, 1.25)?)?;
    let mono_family = runtime.fonts().default_font(FontRole::Monospace)?;
    let field_value = runtime.signal("Hello world".to_owned());
    let root = runtime.mount_tree(Element::new(
        "root",
        Column::new([
            Element::new("plain", Label::new("Non-Noto plain label")),
            Element::new(
                "rich",
                Label::new(
                    RichText::new()
                        .icon(Icon::Settings)
                        .gap()
                        .text("Status ")
                        .span(
                            TextSpan::new("42.00")
                                .font_family(mono_family)
                                .color_role(ColorRole::Primary),
                        ),
                ),
            ),
            Element::new(
                "ellipsis",
                Label::new("MMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMM")
                    .overflow(TextOverflow::Ellipsis),
            ),
            Element::new("turned", Label::new("Axis").turned(QuarterTurn::Left)),
            Element::new("field", TextField::new(field_value.clone())),
        ]),
    ))?;

    for mode in [TextRenderingMode::PhaseLine, TextRenderingMode::LineMask] {
        runtime.ui_settings().set_text_rendering(mode)?;
        let scene = draw(&mut runtime);
        assert!(!scene.masks().is_empty());
        assert!(runtime.validation_report().issues.is_empty());
        #[cfg(feature = "cpu")]
        {
            let frame = pert_ui::cpu::CpuRenderer::new().render(&scene)?;
            let pixels = frame.pixels().as_chunks::<4>().0;
            assert!(
                pixels
                    .iter()
                    .any(|&px| px != [0, 0, 0, 0] && px != pixels[0])
            );
        }
    }

    // Ellipsized label truncated cleanly under the non-Noto font.
    let truncated = runtime
        .inspect()
        .components
        .into_iter()
        .find(|c| c.key == "ellipsis")
        .and_then(|c| c.details.properties.get("truncated").cloned());
    assert_eq!(truncated, Some(InspectValue::Bool(true)));

    // Paragraph shaping, selection and hit-testing work with the non-Noto font.
    let field_id = runtime.find(&root, &["field"])?.ok_or("field")?;
    let paragraph = runtime.event(&field_id, |cx| {
        cx.paragraph(
            "Non-Noto paragraph wrapping test",
            Some(90.0),
            TextStyle::Body,
            ParagraphDirection::Auto,
        )
    })??;
    assert!(paragraph.size().width() > 0.0 && paragraph.size().height() > 0.0);
    let sel = paragraph.selection(0, 8)?;
    assert!(!paragraph.rectangles(sel)?.is_empty());

    // Interactive editing works under the non-Noto font.
    let mut driver = pert_ui::testing::Driver::new(&mut runtime);
    driver.click(&field_id)?;
    driver.type_text("!")?;
    assert_eq!(field_value.get()?, "Hello world!");
    assert!(runtime.validation_report().issues.is_empty());
    Ok(())
}

#[test]
fn label_weight_and_format_ellipsis_icons_and_reconciliation() -> Result {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(360.0, 320.0, 1.0)?)?;
    let weight = ui.signal(FontWeight::NORMAL);
    let weight_read = weight.read_only();
    let adorned_weight = ui.signal(FontWeight::NORMAL);
    let adorned_read = adorned_weight.read_only();
    let root = ui.mount_tree(Element::new(
        "root",
        Column::new([
            Element::new(
                "dynamic",
                Dynamic::new(weight_read, |_, w| {
                    Label::new("MMMMMMMM")
                        .weight(*w)
                        .style(TextStyle::Heading)
                        .key("label")
                }),
            ),
            Element::new(
                "formatted",
                Label::new("MMMMMMMM")
                    .format(TextFormat::new(TextStyle::Heading).with_weight(FontWeight::BOLD)),
            ),
            Element::new(
                "ellipsis-plain-end",
                Container::new(Element::new(
                    "ellipsis-plain-end-label",
                    Label::new("A bold label that must truncate cleanly")
                        .weight(FontWeight::BOLD)
                        .overflow(TextOverflow::Ellipsis),
                ))
                .preferred_size(Size::new(110.0, 28.0)?),
            ),
            Element::new(
                "ellipsis-plain-mid",
                Container::new(Element::new(
                    "ellipsis-plain-mid-label",
                    Label::new("A bold label that must truncate cleanly")
                        .weight(FontWeight::BOLD)
                        .overflow(TextOverflow::MiddleEllipsis),
                ))
                .preferred_size(Size::new(110.0, 28.0)?),
            ),
            Element::new(
                "ellipsis-icons-end",
                Container::new(Element::new(
                    "ellipsis-icons-end-label",
                    Dynamic::new(adorned_read, |_, w| {
                        Label::new("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
                            .weight(*w)
                            .leading_icon(Icon::Info)
                            .trailing_icon(Icon::Check)
                            .overflow(TextOverflow::Ellipsis)
                            .key("inner")
                    }),
                ))
                .preferred_size(Size::new(200.0, 28.0)?),
            ),
            Element::new(
                "ellipsis-icons-mid",
                Container::new(Element::new(
                    "ellipsis-icons-mid-label",
                    Label::new("A bold label with both icon slots")
                        .weight(FontWeight::BOLD)
                        .leading_icon(Icon::Info)
                        .trailing_icon(Icon::Check)
                        .overflow(TextOverflow::MiddleEllipsis),
                ))
                .preferred_size(Size::new(140.0, 28.0)?),
            ),
            Element::new(
                "rich-weight",
                Label::new(
                    RichText::new()
                        .text("Normal ")
                        .span(TextSpan::new("Bold").weight(FontWeight::BOLD)),
                ),
            ),
            Element::new(
                "rich-ellipsis",
                Container::new(Element::new(
                    "rich-ellipsis-label",
                    Label::new(RichText::new().span(
                        TextSpan::new("Single span bold text that clips").weight(FontWeight::BOLD),
                    ))
                    .overflow(TextOverflow::Ellipsis),
                ))
                .preferred_size(Size::new(70.0, 28.0)?),
            ),
        ]),
    ))?;

    let normal_scene = draw(&mut ui);
    let dynamic_id = ui.find(&root, &["dynamic"])?.ok_or("dynamic")?;
    let formatted_id = ui.find(&root, &["formatted"])?.ok_or("formatted")?;
    let normal_bounds = ui.bounds(&dynamic_id)?.ok_or("dynamic bounds")?;
    let formatted_bounds = ui.bounds(&formatted_id)?.ok_or("formatted bounds")?;
    assert!(
        formatted_bounds.width() > normal_bounds.width(),
        "bold heading should measure wider than normal heading"
    );

    // Reconciling weight from NORMAL to BOLD re-layouts and matches `format(...)`.
    weight.set(FontWeight::BOLD)?;
    let bold_scene = draw(&mut ui);
    let bold_bounds = ui.bounds(&dynamic_id)?.ok_or("bold dynamic bounds")?;
    assert!((bold_bounds.width() - formatted_bounds.width()).abs() < 0.01);
    #[cfg(feature = "cpu")]
    {
        let normal_img = pert_ui::cpu::CpuRenderer::new().render(&normal_scene)?;
        let bold_img = pert_ui::cpu::CpuRenderer::new().render(&bold_scene)?;
        assert_ne!(normal_img.pixels(), bold_img.pixels());
    }
    let _ = (&normal_scene, &bold_scene);

    // Switching the icon-adorned ellipsized label from NORMAL to BOLD changes
    // both its fitted truncation and its final rendered pixels (confirming bold
    // weight survives fitting AND rebuilding the adorned RichText).
    let adorned_normal_shown = ui
        .inspect()
        .components
        .into_iter()
        .find(|c| c.key == "inner")
        .and_then(|c| c.details.properties.get("shown").cloned());
    let adorned_normal_scene = draw(&mut ui);
    adorned_weight.set(FontWeight::BOLD)?;
    let adorned_bold_scene = draw(&mut ui);
    let adorned_bold_shown = ui
        .inspect()
        .components
        .into_iter()
        .find(|c| c.key == "inner")
        .and_then(|c| c.details.properties.get("shown").cloned());
    assert_ne!(
        adorned_normal_shown, adorned_bold_shown,
        "bold adorned label should fit differently than normal"
    );
    #[cfg(feature = "cpu")]
    {
        let before = pert_ui::cpu::CpuRenderer::new().render(&adorned_normal_scene)?;
        let after = pert_ui::cpu::CpuRenderer::new().render(&adorned_bold_scene)?;
        assert_ne!(before.pixels(), after.pixels());
    }
    let _ = (&adorned_normal_scene, &adorned_bold_scene);

    // All four plain/adorned End/Middle ellipsis combinations truncate within bounds.
    for (path, key, max_width) in [
        (
            &["ellipsis-plain-end", "ellipsis-plain-end-label"][..],
            "ellipsis-plain-end-label",
            110.0,
        ),
        (
            &["ellipsis-plain-mid", "ellipsis-plain-mid-label"][..],
            "ellipsis-plain-mid-label",
            110.0,
        ),
        (
            &["ellipsis-icons-end", "ellipsis-icons-end-label", "inner"][..],
            "inner",
            200.0,
        ),
        (
            &["ellipsis-icons-mid", "ellipsis-icons-mid-label"][..],
            "ellipsis-icons-mid-label",
            140.0,
        ),
    ] {
        let id = ui.find(&root, path)?.ok_or("ellipsis label")?;
        let bounds = ui.bounds(&id)?.ok_or("ellipsis bounds")?;
        assert!(bounds.width() <= max_width);
        let props = &ui
            .inspect()
            .components
            .into_iter()
            .find(|c| c.key == key)
            .ok_or("inspect")?
            .details
            .properties;
        assert_eq!(props.get("truncated"), Some(&InspectValue::Bool(true)));
        let Some(InspectValue::Text(shown)) = props.get("shown") else {
            return Err("expected shown truncation text".into());
        };
        assert!(shown.contains('…'));
    }

    // Weighted single-span RichText keeps the rich clipping contract (no inserted '…').
    let rich_props = &ui
        .inspect()
        .components
        .into_iter()
        .find(|c| c.key == "rich-ellipsis-label")
        .ok_or("rich-ellipsis-label")?
        .details
        .properties;
    assert_eq!(rich_props.get("truncated"), Some(&InspectValue::Bool(true)));
    assert_eq!(
        rich_props.get("shown"),
        Some(&InspectValue::Text(
            "Single span bold text that clips".into()
        ))
    );

    assert!(ui.validation_report().issues.is_empty());
    Ok(())
}

#[test]
fn selectable_text_weight_reconciles_selection_and_copy() -> Result {
    use pert_ui::testing::HostIntegration;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[derive(Clone, Default)]
    struct Memory(Rc<RefCell<String>>);
    impl Clipboard for Memory {
        fn read_text(&mut self) -> std::result::Result<String, ClipboardError> {
            Ok(self.0.borrow().clone())
        }
        fn write_text(&mut self, text: &str) -> std::result::Result<(), ClipboardError> {
            *self.0.borrow_mut() = text.to_owned();
            Ok(())
        }
    }

    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(400.0, 120.0, 1.0)?)?;
    let clipboard = Memory::default();
    ui.set_clipboard(clipboard.clone())?;
    let bold = ui.signal(false);
    let bold_read = bold.read_only();
    let root = ui.mount_tree(Element::new(
        "root",
        Wrap::new([Element::new(
            "dynamic",
            Dynamic::new(bold_read, |_, is_bold| {
                let weight = if *is_bold {
                    FontWeight::BOLD
                } else {
                    FontWeight::NORMAL
                };
                SelectableText::new("Selectable weight check")
                    .weight(weight)
                    .wrap(false)
                    .key("text")
            }),
        )]),
    ))?;
    ui.flush(Duration::ZERO)?;
    let text_id = ui.find(&root, &["dynamic", "text"])?.ok_or("text")?;
    let normal_width = ui.bounds(&text_id)?.ok_or("normal bounds")?.width();

    assert_eq!(
        ui.text_command(&text_id, TextCommand::SelectAll)?,
        TextCommandOutcome::Handled
    );
    assert_eq!(
        ui.text_command(&text_id, TextCommand::Copy)?,
        TextCommandOutcome::Handled
    );
    assert_eq!(*clipboard.0.borrow(), "Selectable weight check");

    // Switching to BOLD triggers layout, widens the text, and preserves copyable selection.
    bold.set(true)?;
    ui.flush(Duration::ZERO)?;
    let bold_width = ui.bounds(&text_id)?.ok_or("bold bounds")?.width();
    assert!(bold_width > normal_width);
    clipboard.0.borrow_mut().clear();
    assert_eq!(
        ui.text_command(&text_id, TextCommand::Copy)?,
        TextCommandOutcome::Handled
    );
    assert_eq!(*clipboard.0.borrow(), "Selectable weight check");
    Ok(())
}

#[test]
fn custom_component_contexts_accept_text_format_and_reserved_columns_stay_stable() -> Result {
    struct CustomText;
    impl Component for CustomText {
        fn update(&mut self, _: &mut UpdateContext) -> std::result::Result<(), RuntimeError> {
            Ok(())
        }
        fn measure(
            &self,
            cx: &MeasureContext<'_>,
            _: Constraints,
        ) -> std::result::Result<Size, RuntimeError> {
            let bold = TextFormat::new(TextStyle::Body).with_weight(FontWeight::BOLD);
            let plain = cx.text("Custom", None, bold)?;
            let rich = cx.rich_text(&RichText::from("Custom"), None, bold)?;
            let fitted = cx.fitted_text("Custom", 200.0, bold, TextOverflow::Ellipsis)?;
            let para = cx.paragraph("Custom", None, bold, ParagraphDirection::Auto)?;
            assert!((plain.size().width() - rich.size().width()).abs() < 0.01);
            assert!((plain.size().width() - fitted.layout().size().width()).abs() < 0.01);
            assert!(para.size().width() > 0.0);
            Ok(plain.size())
        }
        fn paint(&self, painter: &mut Painter) -> std::result::Result<(), DrawError> {
            let bold = TextFormat::new(TextStyle::Body).with_weight(FontWeight::BOLD);
            let t = painter.text("Custom", None, bold)?;
            let r = painter.rich_text(&RichText::from("Custom"), None, bold)?;
            t.paint(painter, Point::ZERO, painter.color(ColorRole::OnSurface))?;
            let _ = r;
            Ok(())
        }
    }

    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(400.0, 120.0, 1.0)?)?;
    let selected = ui.signal(false);
    let selected_read = selected.read_only();
    let root = ui.mount_tree(Element::new(
        "root",
        Column::new([
            Element::new("custom", CustomText),
            Element::new(
                "row",
                Row::new([
                    Element::new(
                        "col-a",
                        Container::new(Element::new(
                            "name",
                            Dynamic::new(selected_read, |_, is_selected| {
                                Label::new("Track 01")
                                    .weight(if *is_selected {
                                        FontWeight::BOLD
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .overflow(TextOverflow::Ellipsis)
                                    .key("label")
                            }),
                        ))
                        .preferred_size(Size::new(140.0, 28.0)?),
                    ),
                    Element::new("col-b", Label::new("Value")),
                ]),
            ),
        ]),
    ))?;

    let custom_id = ui.find(&root, &["custom"])?.ok_or("custom")?;
    let col_b_id = ui.find(&root, &["row", "col-b"])?.ok_or("col-b")?;
    let row_id = ui.find(&root, &["row"])?.ok_or("row")?;

    // Verify EventContext::{text, paragraph} accept TextFormat and widen under BOLD.
    let (ev_normal, ev_bold, ev_para_bold) = ui.event(&custom_id, |cx| {
        let n = cx.text("MMMM", None, TextStyle::Body)?;
        let bold = TextFormat::new(TextStyle::Body).with_weight(FontWeight::BOLD);
        let b = cx.text("MMMM", None, bold)?;
        let p = cx.paragraph("MMMM", None, bold, ParagraphDirection::Auto)?;
        Ok::<_, RuntimeError>((n.size().width(), b.size().width(), p.size().width()))
    })??;
    assert!(ev_bold > ev_normal);
    assert!(ev_para_bold > ev_normal);

    // Reserved column widths and row heights stay identical at 100% and 125% UI zoom
    // when toggling BOLD on the row label.
    for zoom in [1.0, 1.25] {
        ui.ui_settings().set_zoom(UiZoom::new(zoom)?)?;
        selected.set(false)?;
        let _ = draw(&mut ui);
        let col_b_normal = ui.bounds(&col_b_id)?.ok_or("col-b normal")?;
        let row_normal = ui.bounds(&row_id)?.ok_or("row normal")?;

        selected.set(true)?;
        let _ = draw(&mut ui);
        let col_b_bold = ui.bounds(&col_b_id)?.ok_or("col-b bold")?;
        let row_bold = ui.bounds(&row_id)?.ok_or("row bold")?;

        assert_eq!(
            col_b_normal, col_b_bold,
            "zoom {zoom}: adjacent column moved"
        );
        assert_eq!(row_normal, row_bold, "zoom {zoom}: row height changed");
    }

    // Verify ParagraphLayout paints heavier tile coverage under BOLD than NORMAL.
    struct ParaView {
        weight: FontWeight,
        layout: std::cell::RefCell<Option<ParagraphLayout>>,
    }
    impl Component for ParaView {
        fn update(&mut self, _: &mut UpdateContext) -> std::result::Result<(), RuntimeError> {
            Ok(())
        }
        fn measure(
            &self,
            cx: &MeasureContext<'_>,
            _: Constraints,
        ) -> std::result::Result<Size, RuntimeError> {
            let para = cx.paragraph(
                "Hello",
                None,
                TextFormat::new(TextStyle::Body).with_weight(self.weight),
                ParagraphDirection::Auto,
            )?;
            let size = para.size();
            *self.layout.borrow_mut() = Some(para);
            Ok(size)
        }
        fn paint(&self, painter: &mut Painter) -> std::result::Result<(), DrawError> {
            if let Some(para) = self.layout.borrow().as_ref() {
                para.paint(
                    painter,
                    Point::ZERO,
                    Rect::from_size(painter.size()),
                    Color::WHITE,
                )?;
            }
            Ok(())
        }
    }
    let mask_sum = |scene: &DisplayList| -> u64 {
        scene
            .masks()
            .iter()
            .flat_map(|mask| mask.pixels().iter().map(|&p| u64::from(p)))
            .sum()
    };
    let mut para_ui = crate::support::noto_runtime();
    para_ui.set_viewport(Viewport::new(200.0, 60.0, 1.0)?)?;
    para_ui.mount_tree(Element::new(
        "para",
        ParaView {
            weight: FontWeight::NORMAL,
            layout: Default::default(),
        },
    ))?;
    let para_normal_ink = mask_sum(&draw(&mut para_ui));
    let mut para_bold_ui = crate::support::noto_runtime();
    para_bold_ui.set_viewport(Viewport::new(200.0, 60.0, 1.0)?)?;
    para_bold_ui.mount_tree(Element::new(
        "para",
        ParaView {
            weight: FontWeight::BOLD,
            layout: Default::default(),
        },
    ))?;
    let para_bold_ink = mask_sum(&draw(&mut para_bold_ui));
    assert!(
        para_bold_ink > para_normal_ink,
        "bold paragraph tile coverage ({para_bold_ink}) should exceed normal ({para_normal_ink})"
    );

    // An icon-adorned bold ellipsized label whose text fits renders identical
    // masks to an independently built bold RichText reference with normal icons.
    let render_label =
        |label: Label| -> std::result::Result<Vec<Vec<u8>>, Box<dyn std::error::Error>> {
            let mut ui = crate::support::noto_runtime();
            ui.set_viewport(Viewport::new(200.0, 40.0, 1.0)?)?;
            ui.mount_tree(Element::new("label", label))?;
            let scene = draw(&mut ui);
            Ok(scene
                .masks()
                .iter()
                .map(|mask| mask.pixels().to_vec())
                .collect())
        };
    let adorned_ellipsis = render_label(
        Label::new("OK")
            .weight(FontWeight::BOLD)
            .leading_icon(Icon::Info)
            .trailing_icon(Icon::Check)
            .overflow(TextOverflow::Ellipsis),
    )?;
    let explicit_rich = render_label(Label::new(
        RichText::new()
            .icon(Icon::Info)
            .gap()
            .span(TextSpan::new("OK").weight(FontWeight::BOLD))
            .gap()
            .icon(Icon::Check),
    ))?;
    assert_eq!(adorned_ellipsis, explicit_rich);
    Ok(())
}

#[test]
fn decorations_and_slant_across_modes_scales_turns_shadows_and_palette() -> Result {
    let red = Color::from_srgb8(220, 40, 40, 255);
    let blue = Color::from_srgb8(40, 90, 230, 255);

    // 1. Both rendering modes and fractional/non-binary scales paint decoration lines.
    for scale in [0.9, 1.0, 1.1, 1.25, 1.5, 2.0] {
        let mut ui = crate::support::noto_runtime();
        ui.set_viewport(Viewport::new(320.0, 160.0, scale)?)?;
        ui.mount_tree(Element::new(
            "root",
            Column::new([
                Element::new(
                    "dec",
                    Label::new("Decorated Italic")
                        .weight(FontWeight::BOLD)
                        .font_style(FontStyle::Italic)
                        .underline_color(red)
                        .strikethrough_color(blue),
                ),
                Element::new("dot", Label::new(".").underline_color(red)),
                Element::new(
                    "left",
                    Label::new("Vertical")
                        .font_style(FontStyle::Oblique)
                        .underline_color(red)
                        .turned(QuarterTurn::Left),
                ),
                Element::new(
                    "right",
                    Label::new("Vertical")
                        .underline_color(blue)
                        .turned(QuarterTurn::Right),
                ),
            ]),
        ))?;
        for mode in [TextRenderingMode::PhaseLine, TextRenderingMode::LineMask] {
            ui.ui_settings().set_text_rendering(mode)?;
            let scene = draw(&mut ui);
            let lines: Vec<(Rect, Color)> = scene
                .commands()
                .iter()
                .filter_map(|cmd| match cmd {
                    DrawCommand::FillRect { rect, color } if *color == red || *color == blue => {
                        Some((*rect, *color))
                    }
                    _ => None,
                })
                .collect();
            assert!(
                lines
                    .iter()
                    .any(|(r, c)| *c == red && r.width() > r.height()),
                "scale={scale} mode={mode:?}: expected horizontal red underline"
            );
            assert!(
                lines
                    .iter()
                    .any(|(r, c)| *c == blue && r.width() > r.height()),
                "scale={scale} mode={mode:?}: expected horizontal blue strikethrough"
            );
            assert!(
                lines
                    .iter()
                    .any(|(r, c)| *c == red && r.height() > r.width()),
                "scale={scale} mode={mode:?}: expected vertical Left-turned underline"
            );
            assert!(
                lines
                    .iter()
                    .any(|(r, c)| *c == blue && r.height() > r.width()),
                "scale={scale} mode={mode:?}: expected vertical Right-turned underline"
            );
            // QuarterTurn alignment: the Left-turned underline sits to the right
            // of its turned glyph mask and spans its vertical range, while the
            // Right-turned underline sits to the left of its turned glyph mask.
            let left_masks: Vec<Rect> = scene
                .commands()
                .iter()
                .filter_map(|cmd| match cmd {
                    DrawCommand::DrawMask {
                        rect,
                        turn: QuarterTurn::Left,
                        ..
                    } => Some(*rect),
                    _ => None,
                })
                .collect();
            let right_masks: Vec<Rect> = scene
                .commands()
                .iter()
                .filter_map(|cmd| match cmd {
                    DrawCommand::DrawMask {
                        rect,
                        turn: QuarterTurn::Right,
                        ..
                    } => Some(*rect),
                    _ => None,
                })
                .collect();
            let left_line = lines
                .iter()
                .find(|(r, c)| *c == red && r.height() > r.width())
                .map(|(r, _)| *r)
                .expect("Left-turned underline");
            let right_line = lines
                .iter()
                .find(|(r, c)| *c == blue && r.height() > r.width())
                .map(|(r, _)| *r)
                .expect("Right-turned underline");
            assert!(
                !left_masks.is_empty() && !right_masks.is_empty(),
                "expected turned glyph masks"
            );
            let lm = left_masks[0];
            assert!(
                left_line.x() > lm.x() + lm.width() * 0.5
                    && left_line.x() <= lm.x() + lm.width() + 4.0
                    && left_line.height() >= lm.height() * 0.8
                    && (left_line.y() - lm.y()).abs() <= 4.0,
                "Left-turned underline {left_line:?} must sit on the right edge of glyph mask {lm:?}"
            );
            let rm = right_masks[0];
            assert!(
                right_line.x() + right_line.width() < rm.x() + rm.width() * 0.5
                    && right_line.x() >= rm.x() - 4.0
                    && right_line.height() >= rm.height() * 0.8
                    && (right_line.y() - rm.y()).abs() <= 4.0,
                "Right-turned underline {right_line:?} must sit on the left edge of glyph mask {rm:?}"
            );
            #[cfg(feature = "cpu")]
            {
                let _ = pert_ui::cpu::CpuRenderer::new().render(&scene)?;
            }
        }
        assert!(ui.validation_report().issues.is_empty());
    }

    // 2. Palette role changes recolor decorations without layout; reconciling
    // literal decoration color, role replacement, and SelectableText decoration
    // color updates immediately without stale colors.
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(320.0, 160.0, 1.0)?)?;
    let lit = ui.signal(red);
    let lit_read = lit.read_only();
    let role_sig = ui.signal(ColorRole::Error);
    let role_read = role_sig.read_only();
    let sel_lit = ui.signal(red);
    let sel_lit_read = sel_lit.read_only();
    ui.mount_tree(Element::new(
        "root",
        Column::new([
            Element::new(
                "role",
                Dynamic::new(role_read, |_, r| {
                    Label::new("Role line")
                        .underline_color_role(*r)
                        .key("inner")
                }),
            ),
            Element::new(
                "lit",
                Dynamic::new(lit_read, |_, c| {
                    Label::new("Literal line").underline_color(*c).key("inner")
                }),
            ),
            Element::new(
                "sel-lit",
                Dynamic::new(sel_lit_read, |_, c| {
                    SelectableText::new("Selectable reconcile")
                        .underline_color(*c)
                        .key("inner")
                }),
            ),
        ]),
    ))?;
    let initial = draw(&mut ui);
    let initial_error = Palette::dark().color(ColorRole::Error);
    assert!(initial.commands().iter().any(|cmd| {
        matches!(cmd, DrawCommand::FillRect { color, .. } if *color == initial_error)
    }));
    let green = Color::from_srgb8(30, 200, 70, 255);
    ui.theme()
        .set_color(ThemeMode::Dark, ColorRole::Error, green)?;
    assert!(ui.needs_paint());
    let recolored = draw(&mut ui);
    assert_eq!(initial.masks().len(), recolored.masks().len());
    for (a, b) in initial.masks().iter().zip(recolored.masks()) {
        assert_eq!(
            a.pixels().as_ptr(),
            b.pixels().as_ptr(),
            "palette change must recolor decorations without reshaping or rerasterizing"
        );
    }
    assert!(
        recolored
            .commands()
            .iter()
            .any(|cmd| { matches!(cmd, DrawCommand::FillRect { color, .. } if *color == green) })
    );
    // Role-to-role replacement updates the rendered decoration color.
    let primary = Palette::dark().color(ColorRole::Primary);
    role_sig.set(ColorRole::Primary)?;
    let after_role = draw(&mut ui);
    assert!(
        after_role
            .commands()
            .iter()
            .any(|cmd| { matches!(cmd, DrawCommand::FillRect { color, .. } if *color == primary) })
    );
    assert!(
        !after_role
            .commands()
            .iter()
            .any(|cmd| { matches!(cmd, DrawCommand::FillRect { color, .. } if *color == green) })
    );
    // Literal replacement on both Label and SelectableText updates without stale color.
    lit.set(blue)?;
    sel_lit.set(blue)?;
    let after_lit = draw(&mut ui);
    assert_eq!(
        after_lit
            .commands()
            .iter()
            .filter(|cmd| matches!(cmd, DrawCommand::FillRect { color, .. } if *color == blue))
            .count(),
        2
    );
    assert!(
        !after_lit
            .commands()
            .iter()
            .any(|cmd| { matches!(cmd, DrawCommand::FillRect { color, .. } if *color == red) })
    );

    // 3. Shadows are cast by glyphs only (decorations do not cast shadows).
    let shadow_scene =
        |decorated: bool| -> std::result::Result<DisplayList, Box<dyn std::error::Error>> {
            let mut ui = crate::support::noto_runtime();
            ui.set_viewport(Viewport::new(200.0, 60.0, 1.0)?)?;
            let mut label = Label::new("Shadow").shadow(
                Shadow::new(Length::new(4.0)?),
                Color::from_srgb8(0, 0, 0, 180),
            );
            if decorated {
                label = label.underline(true).strikethrough(true);
            }
            ui.mount_tree(Element::new("label", label))?;
            Ok(draw(&mut ui))
        };
    let s_plain = shadow_scene(false)?;
    let s_dec = shadow_scene(true)?;
    let shadow_count = |scene: &DisplayList| {
        scene
            .commands()
            .iter()
            .filter(|cmd| matches!(cmd, DrawCommand::DrawShadow { .. }))
            .count()
    };
    assert_eq!(shadow_count(&s_plain), 1);
    assert_eq!(shadow_count(&s_dec), 1);
    assert_eq!(s_plain.masks().len(), s_dec.masks().len());
    assert_eq!(s_plain.masks()[0].pixels(), s_dec.masks()[0].pixels());

    // 4. Italic + decorations through Label ellipsis (with & without icon slots)
    // and SelectableText (selecting, copying, disjoint translucent selection).
    use pert_ui::testing::HostIntegration;
    #[derive(Clone, Default)]
    struct Memory(std::rc::Rc<std::cell::RefCell<String>>);
    impl Clipboard for Memory {
        fn read_text(&mut self) -> std::result::Result<String, ClipboardError> {
            Ok(self.0.borrow().clone())
        }
        fn write_text(&mut self, text: &str) -> std::result::Result<(), ClipboardError> {
            *self.0.borrow_mut() = text.to_owned();
            Ok(())
        }
    }
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(300.0, 200.0, 1.0)?)?;
    let clipboard = Memory::default();
    ui.set_clipboard(clipboard.clone())?;
    let root = ui.mount_tree(Element::new(
        "root",
        Column::new([
            Element::new(
                "ell-plain",
                Container::new(Element::new(
                    "label",
                    Label::new("Italic underlined ellipsized text")
                        .font_style(FontStyle::Italic)
                        .underline_color(red)
                        .overflow(TextOverflow::Ellipsis),
                ))
                .preferred_size(Size::new(100.0, 28.0)?),
            ),
            Element::new(
                "ell-icons",
                Container::new(Element::new(
                    "label",
                    Label::new("Italic adorned middle ellipsis text")
                        .font_style(FontStyle::Italic)
                        .leading_icon(Icon::Info)
                        .trailing_icon(Icon::Check)
                        .strikethrough_color(blue)
                        .overflow(TextOverflow::MiddleEllipsis),
                ))
                .preferred_size(Size::new(130.0, 28.0)?),
            ),
            Element::new(
                "selectable",
                SelectableText::new("Italic selectable text")
                    .font_style(FontStyle::Italic)
                    .underline_color(red)
                    .strikethrough_color(blue),
            ),
        ]),
    ))?;
    let scene = draw(&mut ui);
    assert!(
        scene
            .commands()
            .iter()
            .any(|cmd| { matches!(cmd, DrawCommand::FillRect { color, .. } if *color == red) })
    );
    assert!(
        scene
            .commands()
            .iter()
            .any(|cmd| { matches!(cmd, DrawCommand::FillRect { color, .. } if *color == blue) })
    );
    let sel_id = ui.find(&root, &["selectable"])?.ok_or("selectable")?;
    assert_eq!(
        ui.text_command(&sel_id, TextCommand::SelectAll)?,
        TextCommandOutcome::Handled
    );
    assert_eq!(
        ui.text_command(&sel_id, TextCommand::Copy)?,
        TextCommandOutcome::Handled
    );
    assert_eq!(*clipboard.0.borrow(), "Italic selectable text");

    // Translucent explicit decoration inside partially selected SelectableText
    // must be painted under disjoint clips (never double-composited).
    let half_red = Color::from_srgb8(255, 0, 0, 128);
    let mut sel_ui = crate::support::noto_runtime();
    sel_ui.set_viewport(Viewport::new(240.0, 60.0, 1.0)?)?;
    let sel_root = sel_ui.mount_tree(Element::new(
        "sel",
        SelectableText::new("Hello world").underline_color(half_red),
    ))?;
    let _ = draw(&mut sel_ui);
    // Drag across the middle of the word to produce a partial selection.
    sel_ui.pointer_input(PointerEvent::new(
        Point::new(18.0, 10.0)?,
        PointerKind::Press(PointerButton::Primary),
    ))?;
    sel_ui.pointer_input(PointerEvent::new(
        Point::new(56.0, 10.0)?,
        PointerKind::Move,
    ))?;
    sel_ui.pointer_input(PointerEvent::new(
        Point::new(56.0, 10.0)?,
        PointerKind::Release(PointerButton::Primary),
    ))?;
    assert_eq!(sel_ui.find(&sel_root, &[])?, Some(sel_root));
    let partial_scene = draw(&mut sel_ui);
    let red_rects: Vec<Rect> = partial_scene
        .commands()
        .iter()
        .filter_map(|cmd| match cmd {
            DrawCommand::FillRect { rect, color } if *color == half_red && !rect.is_empty() => {
                Some(*rect)
            }
            _ => None,
        })
        .collect();
    assert!(
        red_rects.len() >= 2,
        "partial selection should partition the underline into disjoint rects: {red_rects:?}"
    );
    for (i, a) in red_rects.iter().enumerate() {
        for b in &red_rects[i + 1..] {
            assert!(
                a.intersection(*b).is_empty(),
                "selected and unselected underline rects must not overlap: {a:?} vs {b:?}"
            );
        }
    }
    #[cfg(feature = "cpu")]
    {
        let frame = pert_ui::cpu::CpuRenderer::new().render(&partial_scene)?;
        let sel_bg_color = Palette::dark().color(ColorRole::TextSelection);
        let sel_rect = partial_scene
            .commands()
            .iter()
            .find_map(|cmd| match cmd {
                DrawCommand::FillRect { rect, color } if *color == sel_bg_color => Some(*rect),
                _ => None,
            })
            .expect("selection background rect");
        let under_rect = red_rects
            .iter()
            .find(|r| !r.intersection(sel_rect).is_empty())
            .expect("selected underline rect");
        let sample_x = (under_rect.x() + under_rect.width() * 0.5).floor() as u32;
        let sample_y = under_rect.y().floor() as u32;
        let idx = ((sample_y * frame.width() + sample_x) * 4) as usize;
        let actual = [
            frame.pixels()[idx],
            frame.pixels()[idx + 1],
            frame.pixels()[idx + 2],
        ];
        // Render a single-pass reference (TextSelection + one half_red fill)
        // and a double-pass reference to prove exact single compositing.
        struct RefBlend(Color, Color, usize);
        impl Component for RefBlend {
            fn update(&mut self, _: &mut UpdateContext) -> std::result::Result<(), RuntimeError> {
                Ok(())
            }
            fn paint(&self, p: &mut Painter) -> std::result::Result<(), DrawError> {
                let r = Rect::from_size(p.size());
                p.fill_rect(r, self.0);
                for _ in 0..self.2 {
                    p.fill_rect(r, self.1);
                }
                Ok(())
            }
        }
        let sample_ref =
            |passes: usize| -> std::result::Result<[u8; 3], Box<dyn std::error::Error>> {
                let mut ref_ui = crate::support::noto_runtime();
                ref_ui.set_viewport(Viewport::new(8.0, 8.0, 1.0)?)?;
                ref_ui.mount_tree(Element::new(
                    "ref",
                    RefBlend(sel_bg_color, half_red, passes),
                ))?;
                let scene = draw(&mut ref_ui);
                let img = pert_ui::cpu::CpuRenderer::new().render(&scene)?;
                Ok([img.pixels()[0], img.pixels()[1], img.pixels()[2]])
            };
        let single_rgb = sample_ref(1)?;
        let double_rgb = sample_ref(2)?;
        assert_ne!(single_rgb, double_rgb);
        assert_eq!(
            actual, single_rgb,
            "selected translucent underline must match single-pass compositing (not double {double_rgb:?})"
        );
    }

    // 5. Short-fragment guard (width < thickness) and view-stretched painting
    // (layout prepared at scale 1.0 painted under viewport scale 2.0).
    let narrow_font = {
        let be = |values: &[i32]| -> Vec<u8> {
            values
                .iter()
                .flat_map(|v| (*v as u16).to_be_bytes())
                .collect()
        };
        let characters: Vec<char> = (' '..='~').collect();
        let count = characters.len() as i32 + 1;
        let (mut metrics, mut glyphs, mut offsets) = (be(&[500, 0]), Vec::new(), be(&[0, 0, 0, 0]));
        for &c in &characters {
            let width = if c == 'a' { 30 } else { 500 };
            metrics.extend(be(&[width, 0]));
            if c != ' ' {
                glyphs.extend(be(&[1, 0, 0, width, 700, 3, 0]));
                glyphs.extend([1; 4]);
                glyphs.extend(be(&[0, 0, width, 0, 0, 700, 0, -700]));
            }
            offsets.extend((glyphs.len() as u32).to_be_bytes());
        }
        let mut cmap = be(&[0, 1, 3, 1, 0, 12, 4, 32, 0, 4, 4, 1, 0]);
        cmap.extend(be(&[0x7e, 0xffff, 0, 0x20, 0xffff, 1 - 0x20, 1, 0, 0]));
        let mut os2 = vec![0u8; 78];
        os2[4..6].copy_from_slice(&400u16.to_be_bytes());
        os2[6..8].copy_from_slice(&5u16.to_be_bytes());
        os2[62..64].copy_from_slice(&0x0040u16.to_be_bytes());
        let tables: Vec<(&[u8; 4], Vec<u8>)> = vec![
            (b"OS/2", os2),
            (b"cmap", cmap),
            (b"glyf", glyphs),
            (
                b"head",
                be(&[
                    1, 0, 1, 0, 0, 0, 0x5f0f, 0x3cf5, 0, 1000, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 500,
                    700, 0, 8, 2, 1, 0,
                ]),
            ),
            (
                b"hhea",
                be(&[
                    1, 0, 800, -200, 0, 500, 0, 0, 500, 1, 0, 0, 0, 0, 0, 0, 0, count,
                ]),
            ),
            (b"hmtx", metrics),
            (b"loca", offsets),
            (
                b"maxp",
                be(&[1, 0, count, 4, 1, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0]),
            ),
            (b"name", be(&[0, 0, 6])),
        ];
        let num_tables = tables.len() as u16;
        let max_pow2 = 1u16 << num_tables.ilog2();
        let mut font = be(&[
            1,
            0,
            i32::from(num_tables),
            i32::from(max_pow2 * 16),
            i32::from(num_tables.ilog2() as u16),
            i32::from(num_tables * 16 - max_pow2 * 16),
        ]);
        let mut offset = 12 + 16 * tables.len();
        for (tag, data) in &tables {
            font.extend_from_slice(*tag);
            font.extend(0u32.to_be_bytes());
            font.extend((offset as u32).to_be_bytes());
            font.extend((data.len() as u32).to_be_bytes());
            offset += data.len().next_multiple_of(4);
        }
        for (_, data) in tables {
            font.extend(data);
            font.resize(font.len().next_multiple_of(4), 0);
        }
        FontData::from_owned(font)
    };
    let mut short_ui = Runtime::with_fonts(FontSource::fixed(narrow_font.clone(), narrow_font)?);
    short_ui.set_viewport(Viewport::new(120.0, 40.0, 1.0)?)?;
    short_ui.mount_tree(Element::new("narrow", Label::new("a").underline_color(red)))?;
    let short_scene = draw(&mut short_ui);
    let short_rect = short_scene
        .commands()
        .iter()
        .find_map(|cmd| match cmd {
            DrawCommand::FillRect { rect, color } if *color == red => Some(*rect),
            _ => None,
        })
        .expect("narrow glyph underline rect");
    assert!(
        short_rect.width() < short_rect.height(),
        "short fragment with advance < thickness must keep width < height: {short_rect:?}"
    );

    // View-stretched branch: prepare TextLayout at scale 1.0 and paint under scale 2.0.
    struct StretchedDec {
        cached: std::cell::RefCell<Option<TextLayout>>,
        color: Color,
    }
    impl Component for StretchedDec {
        fn update(&mut self, _: &mut UpdateContext) -> std::result::Result<(), RuntimeError> {
            Ok(())
        }
        fn paint(&self, painter: &mut Painter) -> std::result::Result<(), DrawError> {
            let mut slot = self.cached.borrow_mut();
            if slot.is_none() {
                let fmt = TextFormat::new(TextStyle::Body)
                    .with_underline_color(TextColor::Literal(self.color));
                *slot = Some(painter.text("Stretched", None, fmt)?);
            }
            if let Some(layout) = slot.as_ref() {
                layout.paint(painter, Point::ZERO, Color::WHITE)?;
            }
            Ok(())
        }
    }
    let mut stretch_ui = crate::support::noto_runtime();
    stretch_ui.set_viewport(Viewport::new(200.0, 60.0, 1.0)?)?;
    stretch_ui.mount_tree(Element::new(
        "stretch",
        StretchedDec {
            cached: Default::default(),
            color: red,
        },
    ))?;
    let _ = draw(&mut stretch_ui);
    stretch_ui.set_viewport(Viewport::new(200.0, 60.0, 2.0)?)?;
    let stretched_scene = draw(&mut stretch_ui);
    assert!(
        stretched_scene.commands().iter().any(|cmd| {
            matches!(cmd, DrawCommand::FillRect { rect, color } if *color == red && rect.width() > rect.height())
        }),
        "view-stretched TextLayout must still paint its underline"
    );

    // 6. ParagraphLayout::paint draws clipped decorations and slanted outlines,
    // and skips decorations outside a partial viewport.
    struct DecoratedPara {
        format: TextFormat,
        text: &'static str,
        wrap: Option<f32>,
        partial_clip: Option<Rect>,
        layout: std::cell::RefCell<Option<ParagraphLayout>>,
    }
    impl Component for DecoratedPara {
        fn update(&mut self, _: &mut UpdateContext) -> std::result::Result<(), RuntimeError> {
            Ok(())
        }
        fn measure(
            &self,
            cx: &MeasureContext<'_>,
            _: Constraints,
        ) -> std::result::Result<Size, RuntimeError> {
            let para = cx.paragraph(self.text, self.wrap, self.format, ParagraphDirection::Auto)?;
            let size = para.size();
            *self.layout.borrow_mut() = Some(para);
            Ok(size)
        }
        fn paint(&self, painter: &mut Painter) -> std::result::Result<(), DrawError> {
            if let Some(para) = self.layout.borrow().as_ref() {
                let clip = self
                    .partial_clip
                    .unwrap_or_else(|| Rect::from_size(painter.size()));
                para.paint(painter, Point::ZERO, clip, Color::WHITE)?;
            }
            Ok(())
        }
    }
    let paint_para = |format: TextFormat,
                      text: &'static str,
                      wrap: Option<f32>,
                      partial_clip: Option<Rect>|
     -> std::result::Result<DisplayList, Box<dyn std::error::Error>> {
        let mut ui = crate::support::noto_runtime();
        ui.set_viewport(Viewport::new(240.0, 80.0, 1.0)?)?;
        ui.mount_tree(Element::new(
            "para",
            DecoratedPara {
                format,
                text,
                wrap,
                partial_clip,
                layout: Default::default(),
            },
        ))?;
        Ok(draw(&mut ui))
    };
    let p_upright = paint_para(
        TextFormat::new(TextStyle::Body),
        "Slanted paragraph text",
        None,
        None,
    )?;
    let p_slanted_dec = paint_para(
        TextFormat::new(TextStyle::Body)
            .with_font_style(FontStyle::Oblique)
            .with_underline_color(TextColor::Literal(red))
            .with_strikethrough_color(TextColor::Literal(blue)),
        "Slanted paragraph text",
        None,
        None,
    )?;
    assert_ne!(
        p_upright.masks()[0].pixels(),
        p_slanted_dec.masks()[0].pixels()
    );
    assert!(
        p_slanted_dec
            .commands()
            .iter()
            .any(|cmd| { matches!(cmd, DrawCommand::FillRect { color, .. } if *color == red) })
    );
    assert!(
        p_slanted_dec
            .commands()
            .iter()
            .any(|cmd| { matches!(cmd, DrawCommand::FillRect { color, .. } if *color == blue) })
    );
    let partial_vp = Rect::new(0.0, 0.0, 35.0, 18.0)?;
    let p_full_wrap = paint_para(
        TextFormat::new(TextStyle::Body).with_underline_color(TextColor::Literal(red)),
        "firstline secondline thirdline",
        Some(70.0),
        None,
    )?;
    let p_partial_wrap = paint_para(
        TextFormat::new(TextStyle::Body).with_underline_color(TextColor::Literal(red)),
        "firstline secondline thirdline",
        Some(70.0),
        Some(partial_vp),
    )?;
    let count_red = |scene: &DisplayList| {
        scene
            .commands()
            .iter()
            .filter(|cmd| matches!(cmd, DrawCommand::FillRect { color, .. } if *color == red))
            .count()
    };
    assert!(
        count_red(&p_full_wrap) >= 2,
        "wrapped paragraph should emit multiple underline lines"
    );
    assert_eq!(
        count_red(&p_partial_wrap),
        1,
        "partial viewport must skip decorations on lines outside the viewport"
    );
    let partial_rect = p_partial_wrap
        .commands()
        .iter()
        .find_map(|cmd| match cmd {
            DrawCommand::FillRect { rect, color } if *color == red => Some(*rect),
            _ => None,
        })
        .expect("partially clipped paragraph underline");
    let full_first_rect = p_full_wrap
        .commands()
        .iter()
        .find_map(|cmd| match cmd {
            DrawCommand::FillRect { rect, color } if *color == red => Some(*rect),
            _ => None,
        })
        .expect("full paragraph underline");
    assert!(
        partial_rect.x() + partial_rect.width() <= partial_vp.x() + partial_vp.width() + 1e-3
            && partial_rect.width() < full_first_rect.width(),
        "partial viewport must clip the remaining decoration horizontally: partial={partial_rect:?}, full={full_first_rect:?}"
    );
    Ok(())
}
