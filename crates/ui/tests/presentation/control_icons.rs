//! Leading and item icons on pickers, commands, history lists, property grids,
//! toasts and inline readouts, kept out of built-in scoring, semantics and
//! copied text.

use pert_ui::{
    commands::*,
    prelude::*,
    testing::*,
    windowing::*,
    {
        Density, DisplayList, DrawCommand, FontData, FontError, IconGlyph, LayoutError,
        TextEditError, TextError, TextLimit, TextSource,
    },
};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

fn ui(width: f32, height: f32) -> Result<Runtime> {
    let ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(width, height, 1.0)?)?;
    Ok(ui)
}

fn draw(ui: &mut Runtime) -> Result<DisplayList> {
    let now = ui.now();
    ui.flush(now)?;
    Ok(ui.paint()?)
}

fn custom_glyph(ui: &Runtime, ch: char) -> Result<IconGlyph> {
    let font = ui
        .fonts()
        .register(FontData::from_static(pert_ui_noto::SANS))?;
    Ok(ui.fonts().icon_glyph(font, ch)?)
}

fn metric(ui: &Runtime, role: MetricRole) -> Result<f32> {
    Ok(ui.theme().metrics(Density::Standard)?.metric(role))
}

/// Mask draw rectangles whose centers lie inside `region`, ordered left to right.
fn masks_in(scene: &DisplayList, region: Rect) -> Vec<Rect> {
    let mut rects: Vec<Rect> = scene
        .commands()
        .iter()
        .filter_map(|cmd| match cmd {
            DrawCommand::DrawMask { rect, .. } if region.contains(rect.center()) => Some(*rect),
            _ => None,
        })
        .collect();
    rects.sort_by(|a, b| a.x().total_cmp(&b.x()));
    rects
}

fn mask_pixels(scene: &DisplayList) -> Vec<Vec<u8>> {
    scene
        .masks()
        .iter()
        .map(|mask| mask.pixels().to_vec())
        .collect()
}

fn mask_pixels_in(scene: &DisplayList, region: Rect) -> Vec<Vec<u8>> {
    let masks = scene.masks();
    scene
        .commands()
        .iter()
        .filter_map(|cmd| match cmd {
            DrawCommand::DrawMask { mask, rect, .. } if region.contains(rect.center()) => {
                masks.get(mask.index()).map(|m| m.pixels().to_vec())
            }
            _ => None,
        })
        .collect()
}

#[test]
fn quick_pick_icons_align_rows_across_custom_glyphs_match_context_menu_and_stay_out_of_scoring()
-> Result {
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        let mut ui = ui(640.0, 420.0)?;
        ui.theme().set_mode(mode)?;
        // Narrow proportional glyph 'I' vs standard Icon::Settings vs iconless row.
        let narrow_glyph = custom_glyph(&ui, 'I')?;
        let picker = QuickPickController::new(&ui);
        let root = ui.mount_tree(Element::new(
            "app",
            QuickPick::new(
                picker.clone(),
                Element::new("doc", Label::new("Canvas")),
                |_, _| Ok(PickChoice::Done),
            ),
        ))?;
        ui.flush(ui.now())?;

        // Compare built-in scoring with and without icons: icons never affect ranking.
        let plain_items = vec![
            PickItem::new("custom", "Filter").kind("Module"),
            PickItem::new("std", "Filter").kind("Module"),
            PickItem::new("none", "Filter").kind("Module"),
        ];
        let icon_items = vec![
            PickItem::new("custom", "Filter")
                .icon(narrow_glyph.clone())
                .kind("Module"),
            PickItem::new("std", "Filter")
                .icon(Icon::Settings)
                .kind("Module"),
            PickItem::new("none", "Filter").kind("Module"),
        ];
        assert_eq!(
            PickMatcher::fuzzy().rank("Filter", &icon_items),
            PickMatcher::fuzzy().rank("Filter", &plain_items),
        );

        // Open QuickPick with identical labels across narrow custom glyph, standard icon
        // and iconless row: the rendered label text masks must start at the exact same x.
        picker.open(icon_items)?;
        let mixed_scene = draw(&mut ui)?;
        let driver = Driver::new(&mut ui);
        let surface = driver.find(&root, &["surface"])?;
        let options = driver.exposed_part(&surface, "options")?;
        let sem = driver.semantics(&options)?;
        let names: Vec<_> = sem.items.iter().map(|i| i.name.as_deref()).collect();
        assert_eq!(names, [Some("Filter"), Some("Filter"), Some("Filter")]);

        let custom_row = driver.find(&options, &["custom"])?;
        let std_row = driver.find(&options, &["std"])?;
        let none_row = driver.find(&options, &["none"])?;
        let custom_bounds = ui.bounds(&custom_row)?.expect("custom row");
        let std_bounds = ui.bounds(&std_row)?.expect("std row");
        let none_bounds = ui.bounds(&none_row)?.expect("none row");
        let custom_masks = masks_in(&mixed_scene, custom_bounds);
        let std_masks = masks_in(&mixed_scene, std_bounds);
        let none_masks = masks_in(&mixed_scene, none_bounds);
        // Icon rows draw icon + label + detail; iconless row draws label + detail.
        assert_eq!(custom_masks.len(), 3, "custom row masks ({mode:?})");
        assert_eq!(std_masks.len(), 3, "std row masks ({mode:?})");
        assert_eq!(none_masks.len(), 2, "iconless row masks ({mode:?})");
        assert!(
            (custom_masks[1].x() - none_masks[0].x()).abs() < 0.5,
            "narrow custom glyph text must align with iconless row ({mode:?}): custom={}, none={}",
            custom_masks[1].x(),
            none_masks[0].x()
        );
        assert!(
            (std_masks[1].x() - none_masks[0].x()).abs() < 0.5,
            "standard icon text must align with iconless row ({mode:?}): std={}, none={}",
            std_masks[1].x(),
            none_masks[0].x()
        );

        // Confirm the custom glyph is drawn in both ContextMenu and QuickPick (isolated
        // against identical iconless scenes in the same theme mode).
        let menu_scene_diff = |with_icon: bool| -> Result<Vec<Vec<u8>>> {
            let mut m_ui = self::ui(400.0, 240.0)?;
            m_ui.theme().set_mode(mode)?;
            let glyph = custom_glyph(&m_ui, 'F')?;
            let item = MenuItem::new("filter", "Filter", |_| Ok(()));
            let item = if with_icon {
                item.leading_icon(glyph)
            } else {
                item
            };
            let menu = ContextMenu::new(&m_ui, Label::new("Canvas").key("doc"), vec![item])?;
            m_ui.mount_tree(Element::new("host", menu))?;
            m_ui.flush(m_ui.now())?;
            let at = Point::new(40.0, 12.0)?;
            Driver::new(&mut m_ui).pointer(at, PointerKind::Press(PointerButton::Secondary))?;
            Driver::new(&mut m_ui).pointer(at, PointerKind::Release(PointerButton::Secondary))?;
            let scene = draw(&mut m_ui)?;
            Ok(mask_pixels(&scene))
        };
        assert_ne!(
            menu_scene_diff(true)?,
            menu_scene_diff(false)?,
            "ContextMenu should draw the custom glyph ({mode:?})"
        );
    }

    // Tall IconSize grows QuickPick list_height so a 3-row list does not clip or scroll.
    let mut tall_ui = ui(640.0, 420.0)?;
    let custom_metrics = tall_ui
        .theme()
        .metrics(Density::Standard)?
        .with_metric(MetricRole::IconSize, Length::new(32.0)?)?;
    tall_ui
        .theme()
        .set_metrics(Density::Standard, custom_metrics)?;
    let picker = QuickPickController::new(&tall_ui);
    let root = tall_ui.mount_tree(Element::new(
        "app",
        QuickPick::new(picker.clone(), Label::new("Doc").key("doc"), |_, _| {
            Ok(PickChoice::Done)
        }),
    ))?;
    picker.open(vec![
        PickItem::new("a", "One").icon(Icon::Info),
        PickItem::new("b", "Two").icon(Icon::Check),
        PickItem::new("c", "Three"),
    ])?;
    let _ = draw(&mut tall_ui)?;
    let surface = Driver::new(&mut tall_ui).find(&root, &["surface"])?;
    let options = Driver::new(&mut tall_ui).exposed_part(&surface, "options")?;
    let list_h = tall_ui.bounds(&options)?.expect("list bounds").height();
    let row_a = Driver::new(&mut tall_ui).find(&options, &["a"])?;
    let row_h = tall_ui.bounds(&row_a)?.expect("row bounds").height();
    assert!(
        list_h + 0.5 >= row_h * 3.0,
        "list height {list_h} should fit 3 icon rows of height {row_h}"
    );

    // Foreign-runtime IconGlyph fails when the picker row paints.
    let foreign_ui = ui(200.0, 100.0)?;
    let foreign_glyph = custom_glyph(&foreign_ui, 'X')?;
    let mut local_ui = ui(400.0, 300.0)?;
    let local_picker = QuickPickController::new(&local_ui);
    local_ui.mount_tree(Element::new(
        "app",
        QuickPick::new(
            local_picker.clone(),
            Label::new("Doc").key("doc"),
            |_, _| Ok(PickChoice::Done),
        ),
    ))?;
    local_picker.open(vec![PickItem::new("bad", "Bad").icon(foreign_glyph)])?;
    local_ui.flush(local_ui.now())?;
    assert!(matches!(
        local_ui.paint(),
        Err(DrawError::Runtime(RuntimeError::Font(
            FontError::ForeignFont
        )))
    ));
    Ok(())
}

#[test]
fn command_icon_flows_to_buttons_menus_and_palette_without_doubling_icon_buttons() -> Result {
    let mut ui = ui(640.0, 420.0)?;
    let save = ui.register_command("Save", CommandScope::Application, Vec::new(), |_, _| Ok(()))?;
    let export = ui.register_command("Export", CommandScope::Application, Vec::new(), |_, _| {
        Ok(())
    })?;
    assert_eq!(ui.command_icon(&save)?, None);

    // Foreign glyph is rejected up front without changing the command's icon.
    let foreign_ui = self::ui(200.0, 100.0)?;
    let foreign_glyph = custom_glyph(&foreign_ui, 'Z')?;
    assert_eq!(
        ui.set_command_icon(&save, Some(foreign_glyph.into())),
        Err(RuntimeError::Font(FontError::ForeignFont))
    );
    assert_eq!(ui.command_icon(&save)?, None);

    ui.set_command_icon(&save, Some(Icon::Check.into()))?;
    assert_eq!(
        ui.command_icon(&save)?,
        Some(IconSource::Standard(Icon::Check))
    );

    let context = ui.command_context(CommandSource::Programmatic);
    let entries = ui.commands_for(&context)?;
    assert_eq!(
        entries
            .iter()
            .map(|e| (e.name.as_str(), e.icon.clone()))
            .collect::<Vec<_>>(),
        [
            ("Export", None),
            ("Save", Some(IconSource::Standard(Icon::Check))),
        ]
    );
    assert_eq!(CommandMatcher::fuzzy().rank("sav", &entries), [1]);

    // Equivalent single-button comparison: Button::command carries the command's icon,
    // while Button::command_icon stays a ControlHeight square with a single icon.
    let root = ui.mount_tree(Element::new(
        "body",
        Column::new([
            Element::new("save-btn", Button::command(&ui, &save, |_, _| Ok(()))?),
            Element::new(
                "icon-only-btn",
                Button::command_icon(&ui, &save, Icon::Add, |_, _| Ok(()))?,
            ),
        ]),
    ))?;
    let with_icon_scene = draw(&mut ui)?;
    let save_btn = ui.find_descendant(&root, "save-btn")?.expect("save btn");
    let save_bounds = ui.bounds(&save_btn)?.expect("save bounds");
    let icon_only = ui
        .find_descendant(&root, "icon-only-btn")?
        .expect("icon btn");
    let icon_only_bounds = ui.bounds(&icon_only)?.expect("icon btn bounds");
    let control_h = metric(&ui, MetricRole::ControlHeight)?;
    assert_eq!(icon_only_bounds.width(), control_h);
    assert_eq!(icon_only_bounds.height(), control_h);
    assert_eq!(masks_in(&with_icon_scene, icon_only_bounds).len(), 1);

    // Clear the command icon, redescribe the same button key, and confirm it narrows.
    ui.set_command_icon(&save, None)?;
    ui.reconcile_children(
        &root,
        vec![
            Element::new("save-btn", Button::command(&ui, &save, |_, _| Ok(()))?),
            Element::new(
                "icon-only-btn",
                Button::command_icon(&ui, &save, Icon::Add, |_, _| Ok(()))?,
            ),
        ],
    )?;
    let plain_scene = draw(&mut ui)?;
    let plain_bounds = ui.bounds(&save_btn)?.expect("plain save bounds");
    assert!(
        save_bounds.width() > plain_bounds.width(),
        "Button::command should narrow after clearing command icon: with={}, plain={}",
        save_bounds.width(),
        plain_bounds.width()
    );
    assert_ne!(
        mask_pixels_in(&with_icon_scene, save_bounds),
        mask_pixels_in(&plain_scene, plain_bounds)
    );

    // Restore the icon and test MenuItem::command by actually opening the Menu.
    ui.set_command_icon(&save, Some(Icon::Check.into()))?;
    let menu_root = ui.replace_root(
        &root,
        Element::new(
            "menu-root",
            Column::new([Element::new(
                "file-menu",
                Menu::new(
                    &ui,
                    "File",
                    vec![
                        MenuItem::command(&ui, "save", &save, |_, _| Ok(()))?,
                        MenuItem::command(&ui, "export", &export, |_, _| Ok(()))?,
                        MenuItem::command(&ui, "override", &save, |_, _| Ok(()))?
                            .leading_icon(Icon::Refresh),
                    ],
                )?,
            )]),
        ),
    )?;
    ui.flush(ui.now())?;
    let file_menu = ui
        .find_descendant(&menu_root, "file-menu")?
        .expect("file-menu");
    let trigger = Driver::new(&mut ui).exposed_part(&file_menu, "trigger")?;
    Driver::new(&mut ui).click(&trigger)?;
    let menu_scene = draw(&mut ui)?;
    let list_id = Driver::new(&mut ui).exposed_part(&file_menu, "items")?;
    let list_bounds = ui.bounds(&list_id)?.expect("menu list bounds");
    let menu_masks = mask_pixels_in(&menu_scene, list_bounds);
    // Row 0 ("Save" + Check = 2 masks), Row 1 ("Export" = 1 mask), Row 2 ("Save" + Refresh = 2 masks).
    assert_eq!(
        menu_masks.len(),
        5,
        "opened menu should draw both command icons and all three labels"
    );
    // Row 0's icon (Check) and row 2's icon (Refresh override) differ visually.
    assert_ne!(
        menu_masks[0], menu_masks[3],
        "leading_icon override on MenuItem::command should replace the command's icon"
    );

    // Open CommandPalette and verify Save carries its icon and aligns text with Export.
    let palette = CommandPaletteController::new(&ui);
    let pal_root = ui.replace_root(
        &menu_root,
        Element::new(
            "palette",
            CommandPalette::new(palette.clone(), Label::new("Doc").key("doc")),
        ),
    )?;
    let ctx = ui.command_context(CommandSource::Programmatic);
    palette.open(&mut ui, &ctx)?;
    let palette_scene = draw(&mut ui)?;
    let driver = Driver::new(&mut ui);
    let surface = driver.find(&pal_root, &["surface"])?;
    let options = driver.exposed_part(&surface, "options")?;
    let names: Vec<_> = driver
        .semantics(&options)?
        .items
        .iter()
        .map(|i| i.name.as_deref().map(str::to_owned))
        .collect();
    assert_eq!(names, [Some("Export".to_owned()), Some("Save".to_owned())]);
    let export_id = driver.find(&options, &["command-0"])?;
    let save_id = driver.find(&options, &["command-1"])?;
    let export_bounds = ui.bounds(&export_id)?.expect("export row");
    let save_bounds = ui.bounds(&save_id)?.expect("save row");
    let export_masks = masks_in(&palette_scene, export_bounds);
    let save_masks = masks_in(&palette_scene, save_bounds);
    assert_eq!(export_masks.len(), 1);
    assert_eq!(save_masks.len(), 2);
    assert!(
        (save_masks[1].x() - export_masks[0].x()).abs() < 0.5,
        "CommandPalette icon and iconless row labels must align: save={}, export={}",
        save_masks[1].x(),
        export_masks[0].x()
    );

    // Unregistering rejects both command_icon and set_command_icon with StaleCommand.
    palette.close()?;
    ui.flush(ui.now())?;
    ui.unregister_command(&save)?;
    assert_eq!(ui.command_icon(&save), Err(RuntimeError::StaleCommand));
    assert_eq!(
        ui.set_command_icon(&save, Some(Icon::Check.into())),
        Err(RuntimeError::StaleCommand)
    );
    Ok(())
}

#[test]
fn history_entry_icons_appear_in_navigator_list_without_polluting_tooltips_or_names() -> Result {
    let mut ui = ui(640.0, 320.0)?;
    let history = NavigationHistory::new(&ui)?;
    assert!(history.visit_with_icon("mix", "Mix", Icon::Settings)?);
    // Revisiting the current place records nothing and keeps its icon.
    assert!(!history.visit("mix", "Mix 2")?);
    assert_eq!(
        history.current().get()?.and_then(|e| e.icon().cloned()),
        Some(IconSource::Standard(Icon::Settings))
    );
    assert!(history.visit("edit", "Edit")?);
    assert_eq!(
        history.current().get()?.and_then(|e| e.icon().cloned()),
        None
    );

    let root = ui.mount_tree(Element::new(
        "nav",
        HistoryNavigator::new(&ui, history.clone(), |_, _| Ok(()))?,
    ))?;
    ui.flush(ui.now())?;

    // Open the history picker and verify actual rendered text alignment between rows.
    let history_btn = ui
        .find_descendant(&root, "history")?
        .expect("history button");
    Driver::new(&mut ui).click(&history_btn)?;
    let scene = draw(&mut ui)?;

    let driver = Driver::new(&mut ui);
    let list = driver.find(&root, &["list"])?;
    let surface = driver.find(&list, &["surface"])?;
    let options = driver.exposed_part(&surface, "options")?;
    let sem = driver.semantics(&options)?;
    let names: Vec<_> = sem.items.iter().map(|i| i.name.as_deref()).collect();
    assert_eq!(names, [Some("Edit"), Some("Mix")]);

    let edit_id = driver.find(&options, &["entry-0"])?;
    let mix_id = driver.find(&options, &["entry-1"])?;
    let edit_bounds = ui.bounds(&edit_id)?.expect("edit row");
    let mix_bounds = ui.bounds(&mix_id)?.expect("mix row");
    let edit_masks = masks_in(&scene, edit_bounds);
    let mix_masks = masks_in(&scene, mix_bounds);
    // Edit has label + detail/kind (2 masks); Mix has icon + label + kind (3 masks).
    assert_eq!(edit_masks.len(), 2);
    assert_eq!(mix_masks.len(), 3);
    assert!(
        (mix_masks[1].x() - edit_masks[0].x()).abs() < 0.5,
        "history row text should align: mix={}, edit={}",
        mix_masks[1].x(),
        edit_masks[0].x()
    );
    Ok(())
}

#[test]
fn property_grid_renders_rich_text_and_leading_icons_with_ellipsis_clipping_and_plain_semantics()
-> Result {
    // Compare single-row plain vs rich label: icon widens auto label_width and changes masks.
    let measure_row = |label: TextSource, leading: Option<Icon>| -> Result<(f64, DisplayList)> {
        let mut ui = self::ui(480.0, 160.0)?;
        let val = ui.signal(String::from("0 dB"));
        let mut prop = Property::new("gain", label, TextField::new(val).key("gain-input"));
        if let Some(icon) = leading {
            prop = prop.leading_icon(icon);
        }
        ui.mount_tree(Element::new("grid", PropertyGrid::new([prop])))?;
        let scene = draw(&mut ui)?;
        let width = match ui
            .inspect()
            .components
            .into_iter()
            .find(|c| c.key == "grid")
            .and_then(|c| c.details.properties.get("label_width").cloned())
        {
            Some(InspectValue::Number(n)) => n,
            other => panic!("missing label_width: {other:?}"),
        };
        Ok((width, scene))
    };

    let (plain_w, plain_scene) = measure_row("Longer label name".into(), None)?;
    let (rich_w, rich_scene) = measure_row(
        RichText::from("Longer label name")
            .leading_icon(Icon::VolumeOn)
            .into(),
        None,
    )?;
    let (slot_w, slot_scene) = measure_row("Longer label name".into(), Some(Icon::VolumeOn))?;
    assert!(
        rich_w > plain_w,
        "rich label icon must widen natural label column: rich={rich_w}, plain={plain_w}"
    );
    assert_eq!(rich_w, slot_w);
    assert_ne!(mask_pixels(&plain_scene), mask_pixels(&rich_scene));
    assert_eq!(mask_pixels(&rich_scene), mask_pixels(&slot_scene));

    // Bound label with leading_icon updates live, rejects blank and recovers cleanly.
    let mut ui = ui(480.0, 260.0)?;
    let live_label = ui.signal(String::from("Aux"));
    ui.mount_tree(Element::new(
        "grid",
        PropertyGrid::new([Property::new(
            "aux",
            live_label.read_only(),
            TextField::new(ui.signal(String::from("1"))).key("aux-input"),
        )
        .leading_icon(Icon::Info)]),
    ))?;
    let _ = draw(&mut ui)?;
    let editor_name = |ui: &Runtime| {
        ui.inspect()
            .components
            .into_iter()
            .find(|c| c.key == "aux-input")
            .and_then(|c| c.details.semantics)
            .and_then(|s| s.name)
    };
    assert_eq!(editor_name(&ui).as_deref(), Some("Aux"));
    live_label.set(String::from("   "))?;
    assert_eq!(
        ui.flush(ui.now()),
        Err(RuntimeError::Layout(LayoutError::BlankLabel))
    );
    live_label.set(String::from("Send"))?;
    let _ = draw(&mut ui)?;
    assert_eq!(editor_name(&ui).as_deref(), Some("Send"));

    // Plain property with leading_icon under Ellipsis and MiddleEllipsis uses real ellipsis,
    // handles over-MAX_TEXT_BYTES safely, and stays on one line for multiline rich labels.
    for overflow in [TextOverflow::Ellipsis, TextOverflow::MiddleEllipsis] {
        let mut narrow = self::ui(300.0, 160.0)?;
        let huge = "a".repeat(TextEditError::MAX_TEXT_BYTES + 64);
        let multiline_rich = RichText::new()
            .icon(Icon::Info)
            .gap()
            .span(TextSpan::new("Line 1\nLine 2").color_role(ColorRole::Primary));
        narrow.mount_tree(Element::new(
            "grid",
            PropertyGrid::new([
                Property::new(
                    "long",
                    "Very long property label",
                    TextField::new(narrow.signal(String::from("1"))).key("long-input"),
                )
                .leading_icon(Icon::Info),
                Property::new(
                    "huge",
                    huge,
                    TextField::new(narrow.signal(String::from("2"))).key("huge-input"),
                )
                .leading_icon(Icon::Info),
                Property::new(
                    "multi",
                    multiline_rich,
                    TextField::new(narrow.signal(String::from("3"))).key("multi-input"),
                ),
            ])
            .label_width(Length::new(64.0)?)
            .label_overflow(overflow),
        ))?;
        let scene = draw(&mut narrow)?;
        let grid = narrow
            .inspect()
            .components
            .into_iter()
            .find(|c| c.key == "grid")
            .expect("grid");
        assert_eq!(
            grid.details.properties.get("truncated_rows"),
            Some(&InspectValue::List(vec![
                InspectValue::Text("long".to_owned()),
                InspectValue::Text("huge".to_owned()),
                InspectValue::Text("multi".to_owned()),
            ])),
            "all three rows must report truncation under {overflow:?}"
        );
        // Every label DrawMask emitted in the label column is clipped to <= 64 px wide.
        let label_masks: Vec<_> = scene
            .commands()
            .iter()
            .filter_map(|cmd| match cmd {
                DrawCommand::DrawMask { rect, clip, .. } if rect.x() < 64.0 => Some(*clip),
                _ => None,
            })
            .collect();
        // Each of the 3 icon+text rows emits 2 masks, all clipped to <= 64 px wide.
        assert_eq!(label_masks.len(), 6);
        assert!(
            label_masks
                .iter()
                .all(|clip| { clip.is_some_and(|c| c.x() + c.width() <= 64.5) })
        );
    }

    // Wrapped rich label with a huge IconSize is still clipped to the label column.
    let mut clipped_ui = self::ui(300.0, 160.0)?;
    let big_icons = clipped_ui
        .theme()
        .metrics(Density::Standard)?
        .with_metric(MetricRole::IconSize, Length::new(120.0)?)?;
    clipped_ui
        .theme()
        .set_metrics(Density::Standard, big_icons)?;
    clipped_ui.mount_tree(Element::new(
        "grid",
        PropertyGrid::new([Property::new(
            "big",
            "Big",
            TextField::new(clipped_ui.signal(String::from("1"))).key("big-input"),
        )
        .leading_icon(Icon::Info)])
        .label_width(Length::new(64.0)?),
    ))?;
    let clipped_scene = draw(&mut clipped_ui)?;
    let wrapped_label_clips: Vec<_> = clipped_scene
        .commands()
        .iter()
        .filter_map(|cmd| match cmd {
            DrawCommand::DrawMask { rect, clip, .. } if rect.x() < 64.0 => Some(*clip),
            _ => None,
        })
        .collect();
    assert!(!wrapped_label_clips.is_empty());
    assert!(
        wrapped_label_clips
            .iter()
            .all(|clip| clip.is_some_and(|c| c.x() + c.width() <= 64.5)),
        "wrapped label must clip to the 64-px label column: {wrapped_label_clips:?}"
    );

    // Icon-only RichText has blank plain text and is refused with BlankLabel.
    let mut blank_ui = self::ui(320.0, 120.0)?;
    let val = blank_ui.signal(String::new());
    let err = blank_ui.mount_tree(Element::new(
        "grid",
        PropertyGrid::new([Property::new(
            "bad",
            RichText::new().icon(Icon::Info),
            TextField::new(val).key("bad-input"),
        )]),
    ));
    assert_eq!(err, Err(RuntimeError::Layout(LayoutError::BlankLabel)));
    Ok(())
}

#[test]
fn toast_renders_leading_and_rich_icons_enforces_limits_and_keeps_plain_semantic_names() -> Result {
    let render_toast = |build: fn(&ToastController) -> std::result::Result<(), RuntimeError>| -> Result<(DisplayList, Vec<Option<String>>)> {
        let mut ui = self::ui(480.0, 240.0)?;
        let queue = ToastController::new(&ui);
        let root = ui.mount_tree(Element::new(
            "host",
            ToastHost::new(queue.clone(), Element::new("body", Label::new("Doc"))),
        ))?;
        build(&queue)?;
        let scene = draw(&mut ui)?;
        let stack = ui.find_descendant(&root, "toasts")?.expect("toast stack");
        let names = Driver::new(&mut ui)
            .semantics(&stack)?
            .items
            .into_iter()
            .map(|item| item.name)
            .collect();
        Ok((scene, names))
    };

    let (plain_scene, plain_names) = render_toast(|q| {
        q.push(Toast::new("Saved"))?;
        Ok(())
    })?;
    let (leading_scene, leading_names) = render_toast(|q| {
        q.push(Toast::new("Saved").leading_icon(Icon::Check))?;
        Ok(())
    })?;
    let (rich_scene, rich_names) = render_toast(|q| {
        q.push(Toast::new(
            RichText::from("Saved").leading_icon(Icon::Check),
        ))?;
        Ok(())
    })?;

    assert_eq!(plain_names, [Some("Saved".to_owned())]);
    assert_eq!(leading_names, [Some("Saved".to_owned())]);
    assert_eq!(rich_names, [Some("Saved".to_owned())]);
    assert_ne!(mask_pixels(&plain_scene), mask_pixels(&leading_scene));
    assert_eq!(mask_pixels(&leading_scene), mask_pixels(&rich_scene));

    // Admission rejects fixed messages whose composed icon + gap exceed byte or segment limits.
    let ui_limits = ui(480.0, 240.0)?;
    let limits_queue = ToastController::new(&ui_limits);
    assert_eq!(
        limits_queue
            .push(Toast::new("x".repeat(TextEditError::MAX_TEXT_BYTES)).leading_icon(Icon::Info)),
        Err(RuntimeError::TextEdit(TextEditError::TooLarge))
    );
    let mut max_segments = RichText::new();
    for _ in 0..RichText::MAX_SEGMENTS {
        max_segments = max_segments.text("a");
    }
    assert_eq!(
        limits_queue.push(Toast::new(max_segments.clone()).leading_icon(Icon::Info)),
        Err(RuntimeError::Text(TextError::TooLarge(TextLimit::Segments)))
    );

    // Bound message updates live while retaining leading_icon, and recovers from both
    // byte-limit and segment-limit refusals without losing the previous message and icon.
    let mut ui = ui(480.0, 240.0)?;
    let queue = ToastController::new(&ui);
    let text = ui.signal(RichText::from("Step 1"));
    let root = ui.mount_tree(Element::new(
        "host",
        ToastHost::new(queue.clone(), Element::new("body", Label::new("Doc"))),
    ))?;
    queue.push(Toast::new(text.read_only()).leading_icon(Icon::Info))?;
    let _ = draw(&mut ui)?;
    text.set(RichText::from("Step 2"))?;
    let bound_step2_scene = draw(&mut ui)?;
    // Compare against plain "Step 2" without an icon to prove leading_icon survived the update.
    let (plain_step2_scene, _) = render_toast(|q| {
        q.push(Toast::new("Step 2"))?;
        Ok(())
    })?;
    assert_ne!(
        mask_pixels(&bound_step2_scene),
        mask_pixels(&plain_step2_scene)
    );

    let stack = ui.find_descendant(&root, "toasts")?.expect("toast stack");
    text.set(max_segments)?;
    assert_eq!(
        ui.flush(ui.now()),
        Err(RuntimeError::Text(TextError::TooLarge(TextLimit::Segments)))
    );
    // Previous valid semantics ("Step 2") stay intact while refused, and recovery
    // restores clean painting with the leading icon preserved.
    assert_eq!(
        Driver::new(&mut ui).semantics(&stack)?.items[0]
            .name
            .as_deref(),
        Some("Step 2")
    );
    text.set(RichText::from("Step 2"))?;
    let after_recovery = draw(&mut ui)?;
    assert_eq!(
        mask_pixels(&after_recovery),
        mask_pixels(&bound_step2_scene)
    );
    Ok(())
}

#[test]
fn inline_readout_leading_and_icon_only_captions_stay_fixed_width_and_keep_name_in_toolbar_overflow()
-> Result {
    // 1. Equivalent single-readout comparison: leading_icon reserves space, draws an icon
    //    mask inside the readout bounds, and centers icon-only vertically.
    let render_single = |readout: InlineReadout| -> Result<(Rect, DisplayList)> {
        let mut ui = self::ui(320.0, 80.0)?;
        let root = ui.mount_tree(Element::new(
            "row",
            Row::new([Element::new("tempo", readout).with_label("Tempo")]),
        ))?;
        let scene = draw(&mut ui)?;
        let id = ui.find_descendant(&root, "tempo")?.expect("tempo");
        let bounds = ui.bounds(&id)?.expect("tempo bounds");
        Ok((bounds, scene))
    };

    let (plain_bounds, plain_scene) =
        render_single(InlineReadout::new("90.0").width_hint("999.9").unit("BPM"))?;
    let (icon_bounds, icon_scene) = render_single(
        InlineReadout::new("90.0")
            .leading_icon(Icon::Refresh)
            .width_hint("999.9")
            .unit("BPM"),
    )?;
    let (rich_icon_bounds, rich_icon_scene) = render_single(
        InlineReadout::new("90.0")
            .label(RichText::new().icon(Icon::Refresh))
            .width_hint("999.9")
            .unit("BPM"),
    )?;
    assert!(
        icon_bounds.width() > plain_bounds.width(),
        "leading_icon must reserve width: with={}, plain={}",
        icon_bounds.width(),
        plain_bounds.width()
    );
    assert_eq!(icon_bounds.width(), rich_icon_bounds.width());
    let plain_masks = masks_in(&plain_scene, plain_bounds);
    let icon_masks = masks_in(&icon_scene, icon_bounds);
    let rich_icon_masks = masks_in(&rich_icon_scene, rich_icon_bounds);
    assert_eq!(icon_masks.len(), plain_masks.len() + 1);
    assert_eq!(rich_icon_masks.len(), plain_masks.len() + 1);
    // Icon-only caption is vertically centered inside the readout height.
    let icon_center_y = icon_masks[0].center().y();
    assert!(
        (icon_center_y - icon_bounds.center().y()).abs() <= 2.5,
        "icon-only caption should center vertically: icon_y={icon_center_y}, box_y={}",
        icon_bounds.center().y()
    );

    // Builder order leading_icon(...).label(...) keeps both icon and text, and redescription
    // can replace or clear the leading icon on the same key.
    let mut redesc_ui = ui(320.0, 80.0)?;
    let redesc_root = redesc_ui.mount_tree(Element::new(
        "row",
        Row::new([Element::new(
            "tempo",
            InlineReadout::new("90.0")
                .leading_icon(Icon::Refresh)
                .label("Tempo")
                .width_hint("999.9")
                .unit("BPM"),
        )]),
    ))?;
    let _ = draw(&mut redesc_ui)?;
    let tempo_id = redesc_ui
        .find_descendant(&redesc_root, "tempo")?
        .expect("tempo");
    let with_both_w = redesc_ui.bounds(&tempo_id)?.expect("both").width();
    assert!(with_both_w > icon_bounds.width());
    redesc_ui.reconcile_children(
        &redesc_root,
        vec![Element::new(
            "tempo",
            InlineReadout::new("90.0")
                .label("Tempo")
                .width_hint("999.9")
                .unit("BPM"),
        )],
    )?;
    let _ = draw(&mut redesc_ui)?;
    let without_icon_w = redesc_ui.bounds(&tempo_id)?.expect("no icon").width();
    assert!(without_icon_w < with_both_w);

    // 2. Inside a Toolbar: changing tempo never jumps width, and collapsing into the overflow
    //    surface preserves both the accessible name "Tempo" and the icon mask.
    let mut ui = ui(520.0, 180.0)?;
    let tempo = ui.signal(String::from("90.0"));
    let toolbar = Toolbar::new(
        &ui,
        [
            ToolGroup::new(
                "transport",
                [
                    Element::new("play", Button::new("Play", |_| Ok(()))),
                    Element::new("stop", Button::new("Stop", |_| Ok(()))),
                ],
            )
            .essential(),
            ToolGroup::new(
                "tempo-group",
                [Element::new(
                    "tempo",
                    InlineReadout::new(tempo.read_only())
                        .leading_icon(Icon::Refresh)
                        .width_hint("999.9")
                        .unit("BPM"),
                )
                .with_label("Tempo")],
            ),
        ],
    )?;
    let root = ui.mount_tree(Element::new(
        "col",
        Column::new([Element::new("bar", toolbar)]),
    ))?;
    let strip_scene = draw(&mut ui)?;
    let readout = ui.find_descendant(&root, "tempo")?.expect("tempo readout");
    let strip_bounds = ui.bounds(&readout)?.expect("tempo bounds");
    assert_eq!(strip_bounds.width(), icon_bounds.width());
    assert_eq!(
        masks_in(&strip_scene, strip_bounds).len(),
        icon_masks.len(),
        "toolbar strip readout should paint its icon + value + unit"
    );
    assert_eq!(
        Driver::new(&mut ui).semantics(&readout)?.name.as_deref(),
        Some("Tempo")
    );

    for next in ["120.0", "145.5", "60.0", "240.0"] {
        tempo.set(next.to_owned())?;
        let _ = draw(&mut ui)?;
        assert_eq!(
            ui.bounds(&readout)?.expect("tempo bounds").width(),
            strip_bounds.width(),
            "width jumped at tempo {next}"
        );
    }

    // Narrow the toolbar so tempo-group collapses into the overflow surface, open More,
    // and verify the icon mask and semantic name inside the overflow readout's own bounds.
    ui.set_viewport(Viewport::new(220.0, 180.0, 1.0)?)?;
    let now = ui.now();
    ui.flush(now)?;
    ui.flush(now)?;
    let more = ui.find_descendant(&root, "more")?.expect("more tooltip");
    let more_button = ui.find_descendant(&more, "button")?.expect("more button");
    ui.focus(&more_button)?;
    Driver::new(&mut ui).key(KeyCode::Enter)?;
    let overflow_scene = draw(&mut ui)?;
    let bar_inspect = ui
        .inspect()
        .components
        .into_iter()
        .find(|c| c.key == "bar")
        .expect("bar");
    assert_eq!(
        bar_inspect.details.properties.get("overflow_open"),
        Some(&InspectValue::Bool(true))
    );
    let tempo_in_overflow = ui
        .find_descendant(&root, "tempo")?
        .expect("tempo in overflow");
    let overflow_bounds = ui.bounds(&tempo_in_overflow)?.expect("overflow bounds");
    assert_eq!(
        Driver::new(&mut ui)
            .semantics(&tempo_in_overflow)?
            .name
            .as_deref(),
        Some("Tempo")
    );
    assert_eq!(overflow_bounds.width(), strip_bounds.width());
    assert_eq!(
        masks_in(&overflow_scene, overflow_bounds).len(),
        icon_masks.len(),
        "overflow readout must still paint its icon + value + unit"
    );
    Ok(())
}

#[test]
fn tool_window_option_icons_match_in_panel_and_stripe_menus_across_themes() -> Result {
    fn open_menu_items(ui: &Runtime) -> Vec<(Option<String>, Option<bool>)> {
        ui.inspect()
            .components
            .into_iter()
            .filter(|c| c.visible)
            .filter_map(|c| c.details.semantics)
            .filter(|s| s.role == SemanticRole::Menu && !s.items.is_empty())
            .flat_map(|s| s.items)
            .map(|item| (item.name, item.checked))
            .collect()
    }

    fn menu_panel_bounds(ui: &Runtime) -> Vec<Rect> {
        let mut rects: Vec<Rect> = ui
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
            .filter_map(|c| c.details.box_model.border_box)
            .map(|[x, y, w, h]| Rect::new(x, y, w, h).unwrap())
            .collect();
        rects.sort_by(|a, b| a.x().total_cmp(&b.x()));
        rects
    }

    fn menu_masks(scene: &DisplayList, menu_rect: Rect) -> Vec<Vec<u8>> {
        let masks = scene.masks();
        scene
            .commands()
            .iter()
            .filter_map(|cmd| match cmd {
                DrawCommand::DrawMask {
                    rect,
                    clip: Some(clip),
                    mask,
                    ..
                } if menu_rect.contains(rect.center())
                    && clip.x() >= menu_rect.x() - 0.5
                    && clip.y() >= menu_rect.y() - 0.5
                    && clip.x() + clip.width() <= menu_rect.x() + menu_rect.width() + 0.5
                    && clip.y() + clip.height() <= menu_rect.y() + menu_rect.height() + 0.5 =>
                {
                    Some(masks[mask.index()].pixels().to_vec())
                }
                _ => None,
            })
            .collect()
    }

    fn build_layout(
        controller: &ToolWindowController,
        icons: Option<ToolWindowOptionIcons>,
    ) -> ToolWindowLayout {
        let layout = ToolWindowLayout::new(Element::new("center", Label::new("Center")))
            .edge(ToolEdge::Left, EdgeMode::Stripe)
            .edge(ToolEdge::Right, EdgeMode::Stripe)
            .edge(ToolEdge::Top, EdgeMode::Panels)
            .edge(ToolEdge::Bottom, EdgeMode::Panels)
            .window(
                ToolWindow::new(
                    "samples",
                    "Samples",
                    Element::new("body", Label::new("Body")),
                )
                .expanded(true),
            )
            .controller(controller);
        match icons {
            Some(icons) => layout.option_icons(icons),
            None => layout,
        }
    }

    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        // Baseline text-only menu for comparison.
        let mut plain_ui = ui(640.0, 420.0)?;
        plain_ui.theme().set_mode(mode)?;
        let plain_ctrl = ToolWindowController::new();
        let plain_root =
            plain_ui.mount_tree(Element::new("frame", build_layout(&plain_ctrl, None)))?;
        let _ = draw(&mut plain_ui)?;
        let plain_options = plain_ui
            .find_descendant(&plain_root, "options")?
            .expect("plain options");
        let plain_trigger = plain_ui
            .find_descendant(&plain_options, "button")?
            .expect("plain trigger");
        Driver::new(&mut plain_ui).click(&plain_trigger)?;
        let plain_scene = draw(&mut plain_ui)?;
        let plain_rect = menu_panel_bounds(&plain_ui)[0];
        let plain_top_masks = menu_masks(&plain_scene, plain_rect).len();
        let plain_top_items = open_menu_items(&plain_ui);

        // Open Move submenu in baseline to count plain submenu masks.
        Driver::new(&mut plain_ui).key(KeyCode::ArrowRight)?;
        let plain_sub_scene = draw(&mut plain_ui)?;
        let plain_rects = menu_panel_bounds(&plain_ui);
        assert_eq!(plain_rects.len(), 2, "move submenu opens");
        let plain_sub_masks = menu_masks(&plain_sub_scene, plain_rects[1]).len();

        // Now configure custom + standard icons for all built-in option slots.
        let mut icon_ui = ui(640.0, 420.0)?;
        icon_ui.theme().set_mode(mode)?;
        let move_glyph = custom_glyph(&icon_ui, 'M')?;
        let dock_glyph = custom_glyph(&icon_ui, 'D')?;
        let float_glyph = custom_glyph(&icon_ui, 'F')?;
        let detach_glyph = custom_glyph(&icon_ui, 'W')?;
        let left_glyph = custom_glyph(&icon_ui, 'L')?;
        let right_glyph = custom_glyph(&icon_ui, 'R')?;
        let icons = ToolWindowOptionIcons::new()
            .with_move_submenu(move_glyph)
            .with_overlay(Icon::Visibility)
            .with_dock(dock_glyph)
            .with_float(float_glyph)
            .with_window(detach_glyph)
            .with_edge(ToolEdge::Left, left_glyph)
            .with_edge(ToolEdge::Right, right_glyph)
            .with_edge(ToolEdge::Top, Icon::ChevronUp)
            .with_edge(ToolEdge::Bottom, Icon::ChevronDown);

        let ctrl = ToolWindowController::new();
        let root = icon_ui.mount_tree(Element::new("frame", build_layout(&ctrl, Some(icons))))?;
        let _ = draw(&mut icon_ui)?;

        // 1. Open panel header options menu.
        let options = icon_ui
            .find_descendant(&root, "options")?
            .expect("panel options");
        let trigger = icon_ui
            .find_descendant(&options, "button")?
            .expect("panel options button");
        Driver::new(&mut icon_ui).click(&trigger)?;
        let panel_scene = draw(&mut icon_ui)?;
        let panel_rect = menu_panel_bounds(&icon_ui)[0];
        let panel_top_pixels = menu_masks(&panel_scene, panel_rect);
        let panel_top_masks = panel_top_pixels.len();
        let panel_top_items = open_menu_items(&icon_ui);
        assert_eq!(
            panel_top_masks,
            plain_top_masks + 5,
            "panel options top level adds 5 icon masks (move, overlay, dock, float, window) in {mode:?}"
        );
        assert_eq!(
            panel_top_items, plain_top_items,
            "accessible labels and checked/radio states stay identical in {mode:?}"
        );
        assert!(
            panel_top_items
                .iter()
                .any(|(name, checked)| name.as_deref() == Some("Dock") && *checked == Some(true)),
            "Dock radio mark preserved"
        );
        assert!(
            panel_top_items.iter().any(
                |(name, checked)| name.as_deref() == Some("Overlay") && *checked == Some(false)
            ),
            "Overlay check mark preserved"
        );

        // Open Move submenu from panel menu and inspect its 4 edge icon masks.
        Driver::new(&mut icon_ui).key(KeyCode::ArrowRight)?;
        let panel_sub_scene = draw(&mut icon_ui)?;
        let panel_rects = menu_panel_bounds(&icon_ui);
        assert_eq!(panel_rects.len(), 2);
        let panel_sub_pixels = menu_masks(&panel_sub_scene, panel_rects[1]);
        let panel_sub_masks = panel_sub_pixels.len();
        assert_eq!(
            panel_sub_masks,
            plain_sub_masks + 4,
            "panel Move submenu adds 4 edge icon masks in {mode:?}"
        );
        Driver::new(&mut icon_ui).key(KeyCode::Escape)?;
        Driver::new(&mut icon_ui).key(KeyCode::Escape)?;
        let _ = draw(&mut icon_ui)?;

        // 2. Open stripe context menu via secondary click on the Samples stripe button.
        let stripe_btn_bounds = icon_ui
            .inspect()
            .components
            .into_iter()
            .filter_map(|c| c.details.semantics)
            .flat_map(|s| s.items)
            .find(|item| item.name.as_deref() == Some("Samples"))
            .and_then(|item| item.bounds)
            .expect("Samples stripe item bounds");
        let pt = Point::new(
            stripe_btn_bounds[0] + stripe_btn_bounds[2] / 2.0,
            stripe_btn_bounds[1] + stripe_btn_bounds[3] / 2.0,
        )?;
        icon_ui.pointer_input(PointerEvent::new(
            pt,
            PointerKind::Press(PointerButton::Secondary),
        ))?;
        icon_ui.pointer_input(PointerEvent::new(
            pt,
            PointerKind::Release(PointerButton::Secondary),
        ))?;
        let stripe_scene = draw(&mut icon_ui)?;
        let stripe_rect = menu_panel_bounds(&icon_ui)[0];
        let stripe_top_pixels = menu_masks(&stripe_scene, stripe_rect);
        let stripe_top_masks = stripe_top_pixels.len();
        let stripe_top_items = open_menu_items(&icon_ui);
        assert_eq!(
            stripe_top_masks, panel_top_masks,
            "stripe context menu paints the same top-level icon masks in {mode:?}"
        );
        assert_eq!(
            stripe_top_pixels, panel_top_pixels,
            "stripe context menu and panel menu draw identical top-level glyphs in {mode:?}"
        );
        assert_eq!(stripe_top_items, panel_top_items);

        // Open Move submenu in stripe context menu and verify identical edge glyphs.
        Driver::new(&mut icon_ui).key(KeyCode::ArrowRight)?;
        let stripe_sub_scene = draw(&mut icon_ui)?;
        let stripe_rects = menu_panel_bounds(&icon_ui);
        assert_eq!(stripe_rects.len(), 2);
        assert_eq!(
            menu_masks(&stripe_sub_scene, stripe_rects[1]),
            panel_sub_pixels,
            "stripe Move submenu and panel Move submenu draw identical edge glyphs in {mode:?}"
        );

        // Keyboard action still works: close submenu, arrow down to Overlay and press Enter.
        Driver::new(&mut icon_ui).key(KeyCode::Escape)?;
        Driver::new(&mut icon_ui).key(KeyCode::ArrowDown)?;
        Driver::new(&mut icon_ui).key(KeyCode::Enter)?;
        let _ = draw(&mut icon_ui)?;
        assert!(
            ctrl.is_overlay("samples")?,
            "keyboard Enter on Overlay toggles overlay mode"
        );
    }

    // Re-describing ToolWindowLayout updates option icons without losing state.
    let mut wrap_ui = self::ui(640.0, 420.0)?;
    let wrap_ctrl = ToolWindowController::new();
    let wrap_root = wrap_ui.mount_tree(Element::new(
        "wrap",
        Container::new(Element::new("frame", build_layout(&wrap_ctrl, None))),
    ))?;
    let _ = draw(&mut wrap_ui)?;
    wrap_ctrl.set_overlay("samples", true)?;
    let _ = draw(&mut wrap_ui)?;
    wrap_ui.reconcile_children(
        &wrap_root,
        vec![Element::new(
            "frame",
            build_layout(
                &wrap_ctrl,
                Some(
                    ToolWindowOptionIcons::new()
                        .with_dock(Icon::Download)
                        .with_window(Icon::OpenInNew),
                ),
            ),
        )],
    )?;
    let _ = draw(&mut wrap_ui)?;
    assert!(
        wrap_ctrl.is_overlay("samples")?,
        "redescription with option_icons preserves overlay state"
    );
    let options = wrap_ui
        .find_descendant(&wrap_root, "options")?
        .expect("options");
    let trigger = wrap_ui
        .find_descendant(&options, "button")?
        .expect("trigger");
    Driver::new(&mut wrap_ui).click(&trigger)?;
    let updated_scene = draw(&mut wrap_ui)?;
    let updated_rect = menu_panel_bounds(&wrap_ui)[0];
    // 5 text labels + 1 submenu chevron + 1 overlay check mark + 2 newly added icons = 9 masks
    // (Dock's radio dot is drawn as a shape rather than a mask).
    assert_eq!(
        menu_masks(&updated_scene, updated_rect).len(),
        9,
        "re-described option icons appear in rebuilt panel menu"
    );

    // Foreign-runtime custom IconGlyph is rejected when the menu renders.
    let other_ui = self::ui(200.0, 200.0)?;
    let foreign_glyph = custom_glyph(&other_ui, 'X')?;
    let mut foreign_ui = self::ui(640.0, 420.0)?;
    let foreign_ctrl = ToolWindowController::new();
    let foreign_root = foreign_ui.mount_tree(Element::new(
        "frame",
        build_layout(
            &foreign_ctrl,
            Some(ToolWindowOptionIcons::new().with_window(foreign_glyph)),
        ),
    ))?;
    let _ = draw(&mut foreign_ui)?;
    let foreign_options = foreign_ui
        .find_descendant(&foreign_root, "options")?
        .expect("foreign options");
    let foreign_trigger = foreign_ui
        .find_descendant(&foreign_options, "button")?
        .expect("foreign trigger");
    let err = Driver::new(&mut foreign_ui)
        .click(&foreign_trigger)
        .and_then(|()| {
            let now = foreign_ui.now();
            foreign_ui.flush(now)?;
            foreign_ui.paint()?;
            Ok(())
        });
    assert!(
        matches!(
            err,
            Err(TestError::Runtime(RuntimeError::Font(
                FontError::ForeignFont
            )))
        ),
        "expected ForeignFont for foreign option icon, got {err:?}"
    );
    Ok(())
}
