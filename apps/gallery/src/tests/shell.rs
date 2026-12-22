//! The shell: every page, the page list, the settings menu, zoom and pages in
//! windows of their own.
use super::support::*;
use pert_ui::commands::*;
use pert_ui::inspection::*;
use pert_ui::parameter::*;
use pert_ui::prelude::*;
use pert_ui::testing::HostIntegration;
use pert_ui::testing::*;
use pert_ui::{
    ContentHit, ContentJump, ContentQuery, ContentTarget, Density, DrawCommand, PresentationAction,
    PresentationStatus, RevealOutcome, TextRenderingMode, ThemeMode, UiZoom,
};
use std::time::Duration;

#[test]
fn narrow_status_bar_keeps_the_zoom_controls_visible() {
    let (mut ui, root) = mounted();
    ui.set_viewport(Viewport::new(320., 640., 1.).unwrap())
        .unwrap();
    settle(&mut ui);
    let check = |ui: &Runtime| {
        let footer = find(ui, &root, "status-area");
        for key in ["zoom-out", "zoom-in", "zoom-reset", "zoom-value"] {
            let bounds = ui.bounds(&find(ui, &footer, key)).unwrap().unwrap();
            assert!(
                bounds.width() > 0. && bounds.x() >= 0. && bounds.x() + bounds.width() <= 320.,
                "{key}: {bounds:?}"
            );
        }
    };
    check(&ui);
    open(&mut ui, &root, "breadcrumbs");
    let folder = find(
        &ui,
        &find(&ui, &root, "wide-location"),
        "/home/user/Amiga/MOD",
    );
    click(&mut ui, &folder);
    check(&ui);
}

#[test]
fn every_gallery_page_paints_at_desktop_and_narrow_fractional_scale() {
    let (mut ui, root) = mounted();
    // Every page the gallery mounts, so a new page is covered without an edit.
    let keys = page_keys(&ui, &root);
    assert!(keys.len() > 20, "only {} pages mounted", keys.len());
    let categories = ui
        .children(&find(&ui, &root, "gallery-tabs"))
        .unwrap()
        .len();
    assert!(categories < keys.len(), "pages are grouped into categories");
    // The desktop width at a fractional scale is the case that found the
    // touching-peer false positive: at 960 by 1.25 the grid's rows land on
    // coordinates f32 cannot represent, so neighbours that tile exactly were
    // reported as overlapping.
    for (width, scale) in [(960.0, 1.0), (320.0, 1.25), (960.0, 1.25)] {
        ui.set_viewport(Viewport::new(width, 640.0, scale).unwrap())
            .unwrap();
        for key in &keys {
            open(&mut ui, &root, key);
            assert!(!ui.paint().unwrap().masks().is_empty());
            assert!(
                ui.validation_report().issues.is_empty(),
                "page {key}: {:?}",
                ui.validation_report().issues
            );
            assert_eq!(
                ui.next_deadline().is_some(),
                key == "welcome",
                "animation on {key}"
            );
        }
    }
}
#[test]
fn fixed_gallery_chrome_stays_put_while_split_content_scrolls() {
    let (mut ui, root) = mounted();
    let tabs = find(&ui, &root, "gallery-tabs");
    let heading = find(&ui, &root, "title/settings");
    let chrome = ui.bounds(&heading).unwrap();
    let top = ui.bounds(&tabs).unwrap().unwrap().y();
    open(&mut ui, &root, "splits");
    let split = find(&ui, &find(&ui, &root, "content-first"), "split");
    let before = ui.bounds(&split).unwrap().unwrap().y();
    ui.focus(&split).unwrap();
    ui.flush(ui.now()).unwrap();
    let scrolled = ui.bounds(&split).unwrap().unwrap().y();
    assert!(scrolled < before);
    assert_eq!(ui.bounds(&heading).unwrap(), chrome);
    assert_eq!(ui.bounds(&tabs).unwrap().unwrap().y(), top);
    click_row(&mut ui, &root, "keyboard");
    assert_eq!(ui.bounds(&heading).unwrap(), chrome);
    assert_eq!(ui.bounds(&tabs).unwrap().unwrap().y(), top);
    open(&mut ui, &root, "splits");
    assert_eq!(ui.bounds(&split).unwrap().unwrap().y(), scrolled);
    assert!(ui.validation_report().issues.is_empty());
}
#[test]
fn appearance_controls_change_density_zoom_and_keep_retained_views() {
    let (mut ui, root) = mounted();
    let tabs = find(&ui, &root, "gallery-tabs");
    let identities = ui.children(&tabs).unwrap();
    let list = find(&ui, &root, "page-tree");
    // Start focused: choosing a setting returns focus to where it was, and with
    // nothing focused the titles would keep it.
    ui.focus(&list).unwrap();
    settle(&mut ui);
    for (index, density) in [
        (0, Density::Compact),
        (2, Density::Comfortable),
        (1, Density::Standard),
    ] {
        choose_setting(&mut ui, 1, index);
        assert_eq!(ui.theme().density().unwrap(), density);
        assert_eq!(ui.children(&tabs).unwrap(), identities);
    }
    for (key, factor) in [
        ("zoom-in", 1.1),
        ("zoom-in", 1.25),
        ("zoom-out", 1.1),
        ("zoom-reset", 1.0),
    ] {
        let button = find(&ui, &root, key);
        click(&mut ui, &button);
        assert_eq!(ui.ui_settings().zoom().unwrap().get(), factor);
        assert_eq!(
            text(&ui, "zoom-value"),
            vec![format!("{:.0}%", factor * 100.0)]
        );
        assert_eq!(ui.children(&tabs).unwrap(), identities);
    }
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        ui.theme().set_mode(mode).unwrap();
        for density in [Density::Compact, Density::Standard, Density::Comfortable] {
            ui.theme().set_density(density).unwrap();
            for zoom in [0.75, 1.25, 2.0] {
                ui.ui_settings()
                    .set_zoom(UiZoom::new(zoom).unwrap())
                    .unwrap();
                open(&mut ui, &root, "theme");
                let scene = ui.paint().unwrap();
                assert_eq!(scene.viewport().scale(), zoom);
                assert!(!scene.masks().is_empty());
                assert_eq!(ui.children(&tabs).unwrap(), identities);
                assert!(
                    ui.validation_report().issues.is_empty(),
                    "{mode:?} {density:?} {zoom}: {:?}",
                    ui.validation_report().issues
                );
                assert_eq!(ui.next_deadline(), None);
            }
        }
    }
}

/// Presses the button beside the shown page's title.
fn press_detach(ui: &mut Runtime, root: &WidgetId, key: &str) {
    let button = find(ui, &page(ui, root, key), "detach-page");
    ui.focus(&button).unwrap();
    press(ui, KeyCode::Enter);
    settle(ui);
}

#[test]
fn a_page_opens_in_its_own_window_and_comes_back() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "input");
    let view = page(&ui, &root, "input");
    press_detach(&mut ui, &root, "input");
    let mut requests = ui.take_presentation_requests().unwrap();
    assert_eq!(requests.len(), 1);
    let request = requests.pop().unwrap();
    let PresentationAction::Detach {
        view: requested,
        options,
    } = request.action()
    else {
        panic!("expected a detach request");
    };
    assert_eq!(requested, &view);
    assert_eq!(options.title(), "Knobs & sliders");
    settle(&mut ui);
    let prepared = ui.prepare_detach(requested, options.clone()).unwrap();
    let detached = ui.commit_detach(prepared).unwrap();
    request
        .complete(PresentationStatus::Presented(detached.clone()))
        .unwrap();
    // The same page now presents in its own window, and the gallery shows
    // another one.
    assert_eq!(page(&ui, &root, "input"), view);
    assert_eq!(ui.window_of(&view).unwrap(), detached);
    ui.flush_windows(Duration::ZERO).unwrap();
    assert!(!ui.paint().unwrap().masks().is_empty());
    ui.select_window(&ui.primary_window()).unwrap();
    ui.flush_windows(Duration::ZERO).unwrap();
    assert!(!ui.paint().unwrap().masks().is_empty());
    assert!(ui.validation_report().issues.is_empty());
    assert_ne!(shown_page(&ui), "input");

    ui.redock(&detached).unwrap();
    ui.flush_windows(Duration::ZERO).unwrap();
    assert_eq!(ui.window_of(&view).unwrap(), ui.primary_window());
    assert_eq!(shown_page(&ui), "input");
    let increase = find(&ui, &find(&ui, &root, "editor-0"), "increase");
    click(&mut ui, &increase);
    assert_eq!(parameter_base(&mut ui, "amount"), AnyValue::Continuous(5.0));
}

/// The key of the page the gallery shows.
fn shown_page(ui: &Runtime) -> String {
    let components = ui.inspect().components;
    let selected = |key: &str| {
        components
            .iter()
            .find(|item| item.key == key && item.visible)
            .and_then(|item| match item.details.properties.get("selected") {
                Some(InspectValue::Text(key)) => Some(key.clone()),
                _ => None,
            })
    };
    selected("category-pages").expect("a category shows a page")
}
/// Moves to the row after the marked one with the keyboard, which shows its
/// page and so tells which row was marked.
fn next_in_list(ui: &mut Runtime, root: &WidgetId) -> String {
    ui.focus(&find(ui, root, "page-tree")).unwrap();
    press(ui, KeyCode::ArrowDown);
    settle(ui);
    shown_page(ui)
}

#[test]
fn the_page_list_opens_pages_and_marks_the_one_shown_however_it_was_opened() {
    let (mut ui, root) = mounted();
    assert_eq!(shown_page(&ui), "welcome");
    click_row(&mut ui, &root, "compose");
    assert_eq!(shown_page(&ui), "compose");
    assert_eq!(text(&ui, "status"), ["Opened 1. Compose a view."]);
    // Choosing a category opens it and shows no other page.
    click_row(&mut ui, &root, "controls-forms");
    assert_eq!(shown_page(&ui), "compose");
    click_row(&mut ui, &root, "buttons");
    assert_eq!(shown_page(&ui), "buttons");
    // The list is one Tab stop: arrows move through it and show each page.
    assert_eq!(next_in_list(&mut ui, &root), "controls");
    // A page opened any other way is marked too.
    open(&mut ui, &root, "images");
    settle(&mut ui);
    assert!(list_row_shown(&ui, &root, "images"));
    assert_eq!(next_in_list(&mut ui, &root), "shapes");
    assert!(ui.validation_report().issues.is_empty());
    assert!(ui.next_deadline().is_none());
}

fn list_row_shown(ui: &Runtime, root: &WidgetId, key: &str) -> bool {
    list_row(ui, root, key).is_some()
}

#[test]
fn the_page_list_finds_a_component_by_its_name() {
    let (mut ui, root) = mounted();
    let context = ui.command_context(CommandSource::Programmatic);
    let find_command = gallery_command(&mut ui, "Find a component");
    assert_eq!(find_command.shortcuts, [KeyChord::primary('k')]);
    ui.invoke_command(&find_command.id, context).unwrap();
    settle(&mut ui);
    ui.text_input("multiselect").unwrap();
    settle(&mut ui);
    settle(&mut ui);
    assert!(list_row_shown(&ui, &root, "chips"));
    assert!(!list_row_shown(&ui, &root, "buttons"));
    // Typing finds; it does not leave the page.
    assert_eq!(shown_page(&ui), "welcome");
    for _ in 0..3 {
        press(&mut ui, KeyCode::ArrowDown);
        settle(&mut ui);
    }
    assert_eq!(shown_page(&ui), "chips");
    assert!(ui.validation_report().issues.is_empty());
}

#[test]
fn a_narrow_window_shows_the_page_and_the_list_when_asked() {
    let (mut ui, root) = mounted();
    let shown = |ui: &Runtime, key: &str| {
        let id = ui.inspection_id(&find(ui, &root, key)).unwrap();
        ui.inspect()
            .components
            .iter()
            .any(|item| item.id == id && item.visible)
    };
    assert!(shown(&ui, "page-list") && shown(&ui, "gallery-tabs"));
    ui.set_viewport(Viewport::new(400.0, 640.0, 1.0).unwrap())
        .unwrap();
    settle(&mut ui);
    assert!(!shown(&ui, "page-list") && shown(&ui, "gallery-tabs"));
    let toggle = gallery_command(&mut ui, "Show or hide the page list");
    let button = find(&ui, &root, "toggle-pages");
    click(&mut ui, &button);
    assert!(shown(&ui, "page-list") && !shown(&ui, "gallery-tabs"));
    // Choosing a page shows it, and so does anything that reveals one.
    click_row(&mut ui, &root, "remember");
    assert!(!shown(&ui, "page-list") && shown(&ui, "gallery-tabs"));
    assert_eq!(shown_page(&ui), "remember");
    let context = ui.command_context(CommandSource::Programmatic);
    ui.invoke_command(&toggle.id, context).unwrap();
    settle(&mut ui);
    open(&mut ui, &root, "images");
    assert!(shown(&ui, "gallery-tabs"));
    // A wide window remembers its own choice.
    ui.set_viewport(Viewport::new(960.0, 640.0, 1.0).unwrap())
        .unwrap();
    settle(&mut ui);
    assert!(shown(&ui, "page-list") && shown(&ui, "gallery-tabs"));
    let context = ui.command_context(CommandSource::Programmatic);
    ui.invoke_command(&toggle.id, context).unwrap();
    settle(&mut ui);
    assert!(!shown(&ui, "page-list"));
    assert!(ui.validation_report().issues.is_empty());
    assert!(ui.next_deadline().is_none());
}

/// Roles that present a current value, which a complete description reports.
const VALUED: [SemanticRole; 12] = [
    SemanticRole::Checkbox,
    SemanticRole::Switch,
    SemanticRole::RadioGroup,
    SemanticRole::SegmentedChoice,
    SemanticRole::Slider,
    SemanticRole::NumberInput,
    SemanticRole::TextInput,
    SemanticRole::SearchInput,
    SemanticRole::MultilineTextInput,
    SemanticRole::ComboBox,
    SemanticRole::Readout,
    SemanticRole::ProgressIndicator,
];

/// The semantic completeness rule (docs/verification.md): on every page, each
/// presented component that reports itself interactive has semantics with a
/// role, a resolved non-blank name (its own, its element's label, or one a
/// wrapping `Field` gives it, also through a composite's internal structure)
/// and, for a role that presents a value, that value. A concealed component,
/// one whose semantics are `protected`, reports no value instead. A disabled
/// component reports itself not interactive, so disabled components are
/// checked by their semantics instead: each one is named and offers no
/// actions, and the gallery's known disabled controls must report semantics
/// at all.
///
/// Hidden controls (an unselected tab inside a page, a collapsed section, a
/// closed popup) are checked only where a page shows them, and components
/// that are not interactive are structure and are not required to report
/// semantics. The rule covers the gallery's compositions, not every
/// composition a consumer can build.
#[test]
fn every_interactive_gallery_component_has_complete_semantics() {
    // Disabled controls the gallery always shows; each must report disabled
    // semantics, so a disabled control cannot escape the check by dropping
    // its semantics along with its interactivity.
    const KNOWN_DISABLED: [&str; 3] = ["integer-disabled", "disabled-field", "jump-unavailable"];
    let (mut ui, root) = mounted();
    let mut gaps = std::collections::BTreeSet::new();
    let mut disabled_seen = std::collections::BTreeSet::new();
    for key in page_keys(&ui, &root) {
        open(&mut ui, &root, &key);
        for component in ui.inspect().components {
            let details = &component.details;
            let disabled = details
                .semantics
                .as_ref()
                .is_some_and(|semantics| semantics.disabled);
            if !component.visible || !(details.validation.interactive || disabled) {
                continue;
            }
            if disabled {
                disabled_seen.insert(component.key.clone());
            }
            let at = format!("page {key}: {}", component.key);
            let Some(semantics) = &details.semantics else {
                gaps.insert(format!("{at} reports no semantics"));
                continue;
            };
            let named = semantics
                .name
                .as_deref()
                .is_some_and(|name| !name.trim().is_empty());
            if !named {
                gaps.insert(format!("{at} ({:?}) has no name", semantics.role));
            }
            let concealed = semantics.protected;
            if concealed && semantics.value.is_some() {
                gaps.insert(format!("{at} is concealed but reports a value"));
            }
            if !concealed && VALUED.contains(&semantics.role) && semantics.value.is_none() {
                gaps.insert(format!("{at} ({:?}) reports no value", semantics.role));
            }
            if semantics.disabled && !semantics.actions.is_empty() {
                gaps.insert(format!(
                    "{at} is disabled but offers {:?}",
                    semantics.actions
                ));
            }
        }
    }
    for key in KNOWN_DISABLED {
        if !disabled_seen.contains(key) {
            gaps.insert(format!("{key} does not report disabled semantics"));
        }
    }
    assert!(gaps.is_empty(), "incomplete semantics: {gaps:#?}");
}

#[test]
fn a_category_remembers_the_page_last_shown() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "input");
    open(&mut ui, &root, "images");
    let top = find(&ui, &root, "gallery-tabs");
    let outcome = ui.reveal_child(&top, "controls-forms").unwrap();
    assert_eq!(outcome, pert_ui::ChildReveal::Changed);
    settle(&mut ui);
    assert_eq!(shown_page(&ui), "input");
    assert_eq!(next_in_list(&mut ui, &root), "families");
    assert!(ui.validation_report().issues.is_empty());
    assert!(ui.next_deadline().is_none());
}

#[test]
fn the_gallery_menu_bar_opens_about_and_help_dialogs() {
    let (mut ui, root) = mounted();
    let tabs = find(&ui, &root, "page-tree");
    assert!(!dialog_shown(&ui, "about"));
    // Nothing has focus at start, and F10 still reaches the bar. Help's last
    // row opens About.
    assert_eq!(ui.focused(), None);
    press(&mut ui, KeyCode::F10);
    press(&mut ui, KeyCode::End);
    press(&mut ui, KeyCode::ArrowDown);
    press(&mut ui, KeyCode::End);
    press(&mut ui, KeyCode::Enter);
    assert!(dialog_shown(&ui, "about"));
    let version = format!("pert-ui {}", env!("CARGO_PKG_VERSION"));
    assert!(
        text(&ui, "paragraph-0")
            .iter()
            .any(|t| t.starts_with(&version))
    );
    let close = find(&ui, &find(&ui, &root, "about"), "close");
    click(&mut ui, &close);
    assert!(!dialog_shown(&ui, "about"));
    // Help › Keyboard shortcuts, then Help › Using the gallery; Escape closes.
    for (row, key) in [(0, "shortcuts"), (1, "guide")] {
        ui.focus(&tabs).unwrap();
        settle(&mut ui);
        press(&mut ui, KeyCode::F10);
        press(&mut ui, KeyCode::End);
        press(&mut ui, KeyCode::ArrowDown);
        for _ in 0..row {
            press(&mut ui, KeyCode::ArrowDown);
        }
        press(&mut ui, KeyCode::Enter);
        assert!(dialog_shown(&ui, key), "{key}");
        press(&mut ui, KeyCode::Escape);
        assert!(!dialog_shown(&ui, key), "{key}");
    }
    // The About dialog opens again after its first session ended.
    press(&mut ui, KeyCode::F10);
    press(&mut ui, KeyCode::End);
    press(&mut ui, KeyCode::ArrowDown);
    press(&mut ui, KeyCode::End);
    press(&mut ui, KeyCode::Enter);
    assert!(dialog_shown(&ui, "about"));
    assert!(ui.validation_report().issues.is_empty());
}

#[test]
fn settings_menu_selects_text_rendering() {
    let (mut ui, root) = mounted();
    ui.focus(&find(&ui, &root, "page-tree")).unwrap();
    settle(&mut ui);
    assert_eq!(
        ui.ui_settings().text_rendering().unwrap(),
        TextRenderingMode::PhaseLine
    );
    choose_setting(&mut ui, 5, 0);
    assert_eq!(
        ui.ui_settings().text_rendering().unwrap(),
        TextRenderingMode::LineMask
    );
    choose_setting(&mut ui, 5, 1);
    assert_eq!(
        ui.ui_settings().text_rendering().unwrap(),
        TextRenderingMode::PhaseLine
    );
    assert!(ui.validation_report().issues.is_empty());
}

#[test]
fn the_brand_mark_leads_the_menu_bar_follows_the_theme_and_opens_about() {
    let (mut ui, root) = mounted();
    let mark = find(&ui, &root, "brand-mark");
    let details = |ui: &Runtime| {
        ui.inspect()
            .components
            .into_iter()
            .find(|component| component.key == "brand-mark")
            .unwrap()
            .details
    };
    let semantics = details(&ui).semantics.unwrap();
    assert_eq!(semantics.role, SemanticRole::Button);
    assert_eq!(semantics.name.as_deref(), Some("pert-ui"));
    // It sits before the first title, centered on the title row.
    let [mx, my, _, mh] = ui.bounds(&mark).unwrap().unwrap().values();
    let title = find(&ui, &root, "title/settings");
    let [tx, ty, _, th] = ui.bounds(&title).unwrap().unwrap().values();
    assert!(mx < tx);
    assert!((my + mh / 2.0 - (ty + th / 2.0)).abs() < 0.01);
    // The variant follows the theme mode without describing the bar again.
    let variant = |ui: &Runtime| details(ui).properties["variant"].clone();
    assert_eq!(variant(&ui), InspectValue::Text("dark".into()));
    ui.theme().set_mode(ThemeMode::Light).unwrap();
    settle(&mut ui);
    assert_eq!(variant(&ui), InspectValue::Text("light".into()));
    assert_eq!(find(&ui, &root, "brand-mark"), mark);
    // Enter, or a click, opens About.
    ui.focus(&mark).unwrap();
    settle(&mut ui);
    let contrast = Color::from_srgb8(20, 230, 20, 255);
    ui.theme()
        .set_color(ThemeMode::Light, ColorRole::FocusRing, contrast)
        .unwrap();
    settle(&mut ui);
    // The focused mark uses the shared focus color.
    assert!(
        ui.paint()
            .unwrap()
            .commands()
            .iter()
            .any(|command| match command {
                DrawCommand::FillRect { color, .. }
                | DrawCommand::DrawMask {
                    paint: pert_ui::Paint::Solid(color),
                    ..
                } => *color == contrast,
                DrawCommand::DrawShape { fill, border, .. } => {
                    let paint = pert_ui::Paint::Solid(contrast);
                    *fill == Some(paint) || border.is_some_and(|border| border.paint() == paint)
                }
                _ => false,
            })
    );
    press(&mut ui, KeyCode::Enter);
    assert!(dialog_shown(&ui, "about"));
    press(&mut ui, KeyCode::Escape);
    assert!(!dialog_shown(&ui, "about"));
    // Real pointer input: a press released outside the mark cancels, a press
    // released on it opens About.
    let bounds = ui.bounds(&mark).unwrap().unwrap();
    let primary = PointerButton::Primary;
    let center = bounds.center();
    ui.pointer_input(PointerEvent::new(center, PointerKind::Press(primary)))
        .unwrap();
    let outside = center.offset(0.0, bounds.height() * 4.0).unwrap();
    Driver::new(&mut ui)
        .pointer(outside, PointerKind::Move)
        .unwrap();
    Driver::new(&mut ui)
        .pointer(outside, PointerKind::Release(primary))
        .unwrap();
    settle(&mut ui);
    assert!(
        !dialog_shown(&ui, "about"),
        "a cancelled press opened About"
    );
    Driver::new(&mut ui)
        .pointer(center, PointerKind::Press(primary))
        .unwrap();
    Driver::new(&mut ui)
        .pointer(center, PointerKind::Release(primary))
        .unwrap();
    settle(&mut ui);
    assert!(dialog_shown(&ui, "about"));
    assert!(ui.validation_report().issues.is_empty());
    ui.paint().unwrap();
}

#[test]
fn settings_menu_marks_follow_a_workspace_restore() {
    let (mut ui, root) = mounted();
    ui.focus(&find(&ui, &root, "page-tree")).unwrap();
    settle(&mut ui);
    let dark = ui.capture_workspace().unwrap();
    assert_eq!(ui.theme().mode().unwrap(), ThemeMode::Dark);
    choose_setting(&mut ui, 0, 1);
    assert_eq!(ui.theme().mode().unwrap(), ThemeMode::Light);
    // Restoring sets the theme directly, not through the menu.
    assert!(ui.restore_workspace(&dark).unwrap().is_complete());
    settle(&mut ui);
    assert_eq!(ui.theme().mode().unwrap(), ThemeMode::Dark);
    // Open Settings › Theme without choosing a row and read its marks.
    press(&mut ui, KeyCode::F10);
    press(&mut ui, KeyCode::ArrowDown);
    press(&mut ui, KeyCode::ArrowRight);
    let marks: Vec<_> = ui
        .inspect()
        .components
        .into_iter()
        .filter(|component| component.key == "items" && component.visible)
        .filter_map(|component| component.details.semantics)
        .find(|semantics| {
            semantics
                .items
                .iter()
                .map(|item| item.name.as_deref())
                .eq([Some("Dark"), Some("Light")])
        })
        .expect("the Theme submenu is open")
        .items
        .iter()
        .map(|item| item.checked)
        .collect();
    assert_eq!(marks, [Some(true), Some(false)]);
}

/// The gallery command whose name is `name`, as the palette lists it.
fn gallery_command(ui: &mut Runtime, name: &str) -> CommandEntry {
    let context = ui.command_context(CommandSource::Programmatic);
    ui.commands_for(&context)
        .unwrap()
        .into_iter()
        .find(|entry| entry.name == name)
        .unwrap_or_else(|| panic!("no gallery command {name}"))
}
fn palette_open(ui: &Runtime) -> Option<InspectValue> {
    ui.inspect()
        .components
        .into_iter()
        .find(|c| c.key == "command-palette")
        .and_then(|c| c.details.properties.get("open").cloned())
}

#[test]
fn the_command_palette_opens_from_its_command_and_goes_to_a_page() {
    let (mut ui, root) = mounted();
    ui.focus(&find(&ui, &root, "page-tree")).unwrap();
    settle(&mut ui);
    let show = gallery_command(&mut ui, "Show all commands");
    assert_eq!(show.shortcuts, [KeyChord::primary('p').shifted()]);
    let context = ui.command_context(CommandSource::KeyBinding);
    ui.invoke_command(&show.id, context).unwrap();
    settle(&mut ui);
    assert_eq!(palette_open(&ui), Some(InspectValue::Bool(true)));
    ui.text_input("go to chips").unwrap();
    press(&mut ui, KeyCode::Enter);
    assert_eq!(palette_open(&ui), Some(InspectValue::Bool(false)));
    let chips = page(&ui, &root, "chips");
    assert!(ui.bounds(&chips).unwrap().is_some(), "the page is shown");
    assert_eq!(text(&ui, "status"), ["Opened Chips & multiple choice."]);
    assert!(ui.validation_report().issues.is_empty());
    assert!(ui.next_deadline().is_none());
}

#[test]
fn guide_lists_each_catalogue_destination_its_launch_key_and_what_to_try() {
    let guide = include_str!("../../README.md");
    let mut keys = std::collections::BTreeSet::new();
    for category in crate::catalogue::CATEGORIES {
        for entry in category.pages {
            assert!(keys.insert(entry.key), "duplicate launch key {}", entry.key);
            let row = format!(
                "| {} › {} | `{}` | {} |",
                category.title, entry.title, entry.key, entry.help
            );
            assert!(guide.lines().any(|line| line == row), "{row}");
        }
    }
}

#[test]
fn every_go_to_command_opens_its_page() {
    let (mut ui, root) = mounted();
    for destination in crate::catalogue::CATEGORIES
        .iter()
        .flat_map(|category| category.pages)
    {
        let (page_key, title) = (destination.key, destination.title);
        let entry = gallery_command(&mut ui, &format!("Go to: {title}"));
        let context = ui.command_context(CommandSource::Programmatic);
        assert_eq!(
            ui.invoke_command(&entry.id, context).unwrap(),
            CommandOutcome::Invoked,
            "{title}"
        );
        settle(&mut ui);
        let page = page(&ui, &root, page_key);
        let id = ui.inspection_id(&page).unwrap();
        assert!(
            ui.inspect()
                .components
                .iter()
                .any(|item| item.id == id && item.visible),
            "{title} is not shown"
        );
    }
}

/// Every hit for `text`, searching the whole gallery including collections'
/// rows that are not mounted.
fn content_hits(ui: &Runtime, text: &str) -> Vec<ContentHit> {
    let mut search = ui.content_search(ContentQuery::new(text).unwrap());
    let mut hits = Vec::new();
    loop {
        let step = search.step(ui).unwrap();
        hits.extend(step.hits);
        if step.done {
            return hits;
        }
    }
}

#[test]
fn content_search_finds_a_button_in_a_tab_that_is_not_shown_and_jumps_to_it() {
    let (mut ui, root) = mounted();
    // The Navigation page sits in another category, and the button in a tab
    // of its own strip that is not selected.
    let hits = content_hits(&ui, "output level");
    let hit = hits
        .iter()
        .find(|hit| hit.role == Some(SemanticRole::Button) && hit.text == "Output level")
        .expect("the hidden button is found");
    assert!(!hit.visible);
    let ContentJump::Reveal(RevealOutcome::RevealedAndFocused { .. }) =
        ui.jump_to_content(&hit.target).unwrap()
    else {
        panic!("the jump did not focus the button");
    };
    let focused = ui.focused().expect("the button has focus");
    assert_eq!(ui.key(&focused).unwrap(), "output-level");
    let navigation = page(&ui, &root, "navigation");
    assert!(
        ui.bounds(&navigation).unwrap().is_some(),
        "the page is shown"
    );
}

#[test]
fn content_search_finds_text_in_a_collapsed_section_and_the_jump_opens_it() {
    let (mut ui, _root) = mounted();
    let hits = content_hits(&ui, "options most people never change");
    let hit = hits
        .iter()
        .find(|hit| {
            hit.path
                .as_ref()
                .is_some_and(|path| path.iter().any(|segment| segment == "multiple"))
        })
        .expect("the text in the closed section is found");
    assert!(!hit.visible);
    let ContentJump::Reveal(outcome) = ui.jump_to_content(&hit.target).unwrap() else {
        panic!("not a reveal");
    };
    assert!(outcome.is_revealed(), "{outcome:?}");
    let shown = ui
        .content_search(
            ContentQuery::new("options most people never change")
                .unwrap()
                .hidden(false),
        )
        .step(&ui)
        .unwrap()
        .hits;
    assert!(
        shown.iter().any(|shown| shown.target == hit.target),
        "the section opened"
    );
}

#[test]
fn content_search_finds_a_table_value_outside_the_mounted_rows() {
    let (mut ui, _root) = mounted();
    let hits = content_hits(&ui, "sample 54321");
    let hit = hits
        .iter()
        .find(|hit| matches!(&hit.target, ContentTarget::Row { key, .. } if key == "sample-54321"))
        .expect("the unmounted row is found by its text");
    assert!(hit.text.starts_with("Sample 54321 "), "{}", hit.text);
    let ContentJump::Reveal(outcome) = ui.jump_to_content(&hit.target).unwrap() else {
        panic!("the row was not mounted");
    };
    assert!(outcome.is_revealed(), "{outcome:?}");
    // The row is mounted now and is found as components.
    assert!(
        content_hits(&ui, "sample 54321")
            .iter()
            .any(|hit| matches!(hit.target, ContentTarget::Widget(_)) && hit.text == "Sample 54321")
    );
}

fn search_status(ui: &Runtime) -> Option<InspectValue> {
    ui.inspect()
        .components
        .into_iter()
        .find(|item| item.key == "gallery-search")
        .and_then(|item| item.details.properties.get("status").cloned())
}

#[test]
fn the_gallery_search_lists_content_and_commands_and_jumps_to_a_choice() {
    let (mut ui, root) = mounted();
    let search = gallery_command(&mut ui, "Search the gallery");
    assert_eq!(search.shortcuts, [KeyChord::primary('f').shifted()]);
    let context = ui.command_context(CommandSource::KeyBinding);
    ui.invoke_command(&search.id, context).unwrap();
    settle(&mut ui);
    assert_eq!(search_status(&ui), Some(InspectValue::Text("Open".into())));
    // Content and commands share the picker, each row labelled by kind.
    let shown_kind = |ui: &Runtime, kind: &str| {
        ui.inspect()
            .components
            .into_iter()
            .filter(|item| item.visible)
            .filter_map(|item| item.details.semantics)
            .filter_map(|semantics| semantics.description)
            .any(|text| text.contains(kind))
    };
    assert!(shown_kind(&ui, "Content"));
    ui.text_input("show all commands").unwrap();
    settle(&mut ui);
    assert!(shown_kind(&ui, "Command"));
    // Escape clears the query first and leaves the picker open.
    press(&mut ui, KeyCode::Escape);
    settle(&mut ui);
    assert_eq!(search_status(&ui), Some(InspectValue::Text("Open".into())));
    ui.text_input("output level").unwrap();
    settle(&mut ui);
    // A content row names the page it is on, not its key path.
    let details: Vec<String> = ui
        .inspect()
        .components
        .into_iter()
        .filter(|item| item.visible && item.key == "detail")
        .filter_map(|item| match item.details.properties.get("text") {
            Some(InspectValue::Text(text)) => Some(text.clone()),
            _ => None,
        })
        .collect();
    assert!(
        details.contains(&"Layout & navigation › Navigation · Content".to_owned()),
        "{details:?}"
    );
    // Enter arrives from inside a flush, as a native check's driver delivers
    // it, so the picker closes before the jump's task is delivered.
    ui.defer(|ui| {
        ui.key_input(KeyCode::Enter, KeyAction::Press)?;
        ui.key_input(KeyCode::Enter, KeyAction::Release)?;
        Ok(())
    })
    .unwrap();
    settle(&mut ui);
    // The choice queued the jump during that flush; the next one delivers it.
    settle(&mut ui);
    assert_eq!(
        search_status(&ui),
        Some(InspectValue::Text("Closed".into()))
    );
    let focused = ui.focused().expect("the chosen button has focus");
    assert_eq!(ui.key(&focused).unwrap(), "output-level");
    let navigation = page(&ui, &root, "navigation");
    assert!(
        ui.bounds(&navigation).unwrap().is_some(),
        "the page is shown"
    );
}

#[test]
fn the_gallery_search_finds_a_named_field_by_its_value() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "properties");
    let field = find(&ui, &root, "name-input");
    ui.focus(&field).unwrap();
    settle(&mut ui);
    let primary = KeyCode::primary();
    ui.key_input(primary, KeyAction::Press).unwrap();
    press(&mut ui, KeyCode::KeyA);
    ui.key_input(primary, KeyAction::Release).unwrap();
    ui.text_input("Reverb tail").unwrap();
    settle(&mut ui);
    let search = gallery_command(&mut ui, "Search the gallery");
    let context = ui.command_context(CommandSource::KeyBinding);
    ui.invoke_command(&search.id, context).unwrap();
    settle(&mut ui);
    // The field is named "Name"; typing its value still finds it.
    ui.text_input("reverb").unwrap();
    settle(&mut ui);
    let shown: Vec<String> = ui
        .inspect()
        .components
        .into_iter()
        .filter(|item| item.visible)
        .filter_map(|item| item.details.semantics?.name)
        .collect();
    assert!(
        shown.iter().any(|name| name.contains("Name: Reverb tail")),
        "{shown:?}"
    );
}

#[test]
fn the_library_language_setting_switches_the_library_strings() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "navigation");
    let names = |ui: &Runtime| -> Vec<String> {
        ui.inspect()
            .components
            .into_iter()
            .filter(|component| component.visible)
            .filter_map(|component| component.details.semantics?.name)
            .collect()
    };
    assert!(names(&ui).iter().any(|name| name == "Back"));
    // Settings › Library language › Svenska.
    choose_setting(&mut ui, 4, 1);
    assert_eq!(
        ui.ui_settings().strings().unwrap(),
        crate::language::swedish().unwrap()
    );
    let swedish = names(&ui);
    assert!(swedish.iter().any(|name| name == "Bakåt"), "{swedish:?}");
    assert!(!swedish.iter().any(|name| name == "Back"), "{swedish:?}");
    choose_setting(&mut ui, 4, 0);
    assert!(names(&ui).iter().any(|name| name == "Back"));
    assert!(ui.validation_report().issues.is_empty());
}

#[test]
fn component_alias_search_opens_the_page_and_collection_links_reveal_the_control() {
    let (mut ui, root) = mounted();
    let search = gallery_command(&mut ui, "Search the gallery");
    for (query, title) in [
        ("MultiSelect", "Chips & multiple choice"),
        ("FileDialog", "File dialog"),
    ] {
        let context = ui.command_context(CommandSource::Programmatic);
        ui.invoke_command(&search.id, context).unwrap();
        settle(&mut ui);
        ui.text_input(query).unwrap();
        settle(&mut ui);
        press(&mut ui, KeyCode::Enter);
        settle(&mut ui);
        assert_eq!(text(&ui, "status"), [format!("Opened {title}.")]);
    }
    open(&mut ui, &root, "collections");
    let links = find(&ui, &page(&ui, &root, "collections"), "related-examples");
    let table = find(&ui, &links, "Table");
    click(&mut ui, &table);
    settle(&mut ui);
    let expected = find(&ui, &root, "collections-table");
    let bounds = ui.bounds(&expected).unwrap().unwrap();
    assert!(
        bounds.y() < 640. && bounds.y() + bounds.height() > 0.,
        "table outside viewport: {bounds:?}"
    );
}

/// Opens the page of `key` in a window of its own, as the host does.
fn detach(ui: &mut Runtime, view: &WidgetId) -> NativeWindowId {
    let options = pert_ui::windowing::NativeWindowOptions::new("Page").unwrap();
    let prepared = ui.prepare_detach(view, options).unwrap();
    let window = ui.commit_detach(prepared).unwrap();
    ui.select_window(&ui.primary_window()).unwrap();
    ui.flush_windows(Duration::ZERO).unwrap();
    window
}

#[test]
fn a_category_whose_pages_all_have_windows_is_saved_and_restored() {
    let (mut ui, root) = mounted();
    let (_, strip, ..) = pages(&ui, &root).remove(0);
    let views = ui.children(&strip).unwrap();
    let mut windows = Vec::new();
    for view in &views {
        let key = ui.key(view).unwrap().to_owned();
        open(&mut ui, &root, &key);
        // Captured at once: what the stack knows may be older than its children.
        let options = pert_ui::windowing::NativeWindowOptions::new("Page").unwrap();
        let prepared = ui.prepare_detach(view, options).unwrap();
        windows.push(ui.commit_detach(prepared).unwrap());
        ui.select_window(&ui.primary_window()).unwrap();
        let workspace = ui.capture_workspace().unwrap();
        ui.flush_windows(Duration::ZERO).unwrap();
        let report = ui.restore_workspace(&workspace).unwrap();
        let rejected: Vec<_> = report.rejected().collect();
        assert!(rejected.is_empty(), "{key}: {rejected:?}");
    }
    ui.redock(&windows[0]).unwrap();
    ui.flush_windows(Duration::ZERO).unwrap();
    let key = ui.key(&views[0]).unwrap().to_owned();
    open(&mut ui, &root, &key);
    assert!(ui.bounds(&views[0]).unwrap().is_some());
}

#[test]
fn a_stack_shows_a_page_that_is_mounted_when_the_shown_one_goes() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "welcome");
    let welcome = page(&ui, &root, "welcome");
    let compose = page(&ui, &root, "compose");
    ui.unmount(&welcome).unwrap();
    settle(&mut ui);
    assert!(ui.bounds(&compose).unwrap().is_some());
}

#[test]
fn every_way_to_a_page_shows_it_in_a_narrow_window() {
    let (mut ui, root) = mounted();
    ui.set_viewport(Viewport::new(600.0, 640.0, 1.0).unwrap())
        .unwrap();
    settle(&mut ui);
    let run = |ui: &mut Runtime, name: &str| {
        let id = gallery_command(ui, name).id;
        let context = ui.command_context(CommandSource::KeyBinding);
        ui.invoke_command(&id, context).unwrap();
        settle(ui);
        settle(ui);
    };
    let shown = |ui: &Runtime, id: &WidgetId| {
        let id = ui.inspection_id(id).unwrap();
        let mut components = ui.inspect().components.into_iter();
        components.any(|item| item.id == id && item.visible)
    };
    let list = find(&ui, &root, "page-list");
    let toggle = "Show or hide the page list";
    run(&mut ui, toggle);
    assert!(shown(&ui, &list));
    run(&mut ui, "Go to: Chips & multiple choice");
    let chips = page(&ui, &root, "chips");
    assert!(shown(&ui, &chips) && !shown(&ui, &list));
    assert_eq!(text(&ui, "status"), ["Opened Chips & multiple choice."]);
    // Choosing the page that is shown already, by pointer and by keyboard.
    run(&mut ui, toggle);
    click_row(&mut ui, &root, "chips");
    assert!(shown(&ui, &chips) && !shown(&ui, &list));
    run(&mut ui, toggle);
    ui.focus(&find(&ui, &root, "page-tree")).unwrap();
    press(&mut ui, KeyCode::Enter);
    settle(&mut ui);
    assert!(shown(&ui, &chips) && !shown(&ui, &list));
    assert!(ui.validation_report().issues.is_empty());
}

#[test]
fn the_window_button_of_a_page_in_a_window_brings_it_back() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "input");
    let view = page(&ui, &root, "input");
    let window = detach(&mut ui, &view);
    ui.select_window(&window).unwrap();
    press_detach(&mut ui, &root, "input");
    ui.flush_windows(Duration::ZERO).unwrap();
    let mut requests = ui.take_presentation_requests().unwrap();
    assert_eq!(requests.len(), 1);
    let request = requests.pop().unwrap();
    assert!(matches!(request.action(), PresentationAction::Redock(of) if *of == window));
}

#[test]
fn a_stack_reports_each_change_in_order_and_after_a_failed_report() {
    use crate::shell::PageStack;
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };
    let log = Rc::new(RefCell::new(Vec::new()));
    let fails = Rc::new(Cell::new(false));
    let (seen, refuse) = (log.clone(), fails.clone());
    let page = |key: &str| Tab::new(key, key, Label::new(key).key("text"));
    let stack = PageStack::new([page("a"), page("b"), page("c")], move |_, change| {
        let selected = change.selected.clone().unwrap_or_default();
        seen.borrow_mut().push(selected.clone());
        if refuse.get() {
            refuse.set(false);
            return Err(ApplicationError::from("refused".to_owned()).into());
        }
        Ok(())
    });
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(200.0, 100.0, 1.0).unwrap())
        .unwrap();
    let root = ui
        .mount_tree(Column::new([stack.key("stack")]).key("root"))
        .unwrap();
    settle(&mut ui);
    let stack = ui.find_descendant(&root, "stack").unwrap().unwrap();
    let first = ui.find_descendant(&stack, "a").unwrap().unwrap();
    ui.reveal_child(&stack, "b").unwrap();
    let saved = ui.capture_workspace().unwrap();
    ui.reveal_child(&stack, "a").unwrap();
    let window = detach(&mut ui, &first);
    ui.reveal_child(&stack, "c").unwrap();
    settle(&mut ui);
    log.borrow_mut().clear();
    fails.set(true);
    // Two changes wait for one flush, and the report of the first fails.
    assert!(ui.restore_workspace(&saved).unwrap().is_complete());
    let _ = ui.redock(&window);
    for _ in 0..3 {
        let _ = ui.flush_windows(Duration::ZERO);
    }
    assert_eq!(*log.borrow(), ["b", "a"]);
}

#[test]
fn a_page_asked_for_before_its_stack_was_shown_is_reported() {
    use crate::shell::PageStack;
    use std::{cell::RefCell, rc::Rc};
    let log = Rc::new(RefCell::new(Vec::new()));
    let seen = log.clone();
    let page = |key: &str| Tab::new(key, key, Label::new(key).key("text"));
    let stack = PageStack::new([page("a"), page("b")], move |_, change| {
        seen.borrow_mut().push(change.selected.clone());
        Ok(())
    });
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(200.0, 100.0, 1.0).unwrap())
        .unwrap();
    let root = ui
        .mount_tree(Column::new([stack.key("stack")]).key("root"))
        .unwrap();
    let stack = ui.find_descendant(&root, "stack").unwrap().unwrap();
    ui.set_visible(&stack, false).unwrap();
    settle(&mut ui);
    let _ = ui.reveal_child(&stack, "b");
    settle(&mut ui);
    ui.set_visible(&stack, true).unwrap();
    settle(&mut ui);
    assert_eq!(*log.borrow(), [Some("b".to_owned())]);
}

#[test]
fn a_restore_and_a_reveal_before_a_stack_was_shown_are_both_reported() {
    use crate::shell::PageStack;
    use std::{cell::RefCell, rc::Rc};
    let log = Rc::new(RefCell::new(Vec::new()));
    let mount = |log: &Rc<RefCell<Vec<Option<String>>>>| {
        let seen = log.clone();
        let page = |key: &str| Tab::new(key, key, Label::new(key).key("text"));
        let stack = PageStack::new([page("a"), page("b"), page("c")], move |_, change| {
            seen.borrow_mut().push(change.selected.clone());
            Ok(())
        });
        let mut ui = crate::noto_runtime();
        ui.set_viewport(Viewport::new(200.0, 100.0, 1.0).unwrap())
            .unwrap();
        let root = ui
            .mount_tree(Column::new([stack.key("stack")]).key("root"))
            .unwrap();
        let stack = ui.find_descendant(&root, "stack").unwrap().unwrap();
        (ui, stack)
    };
    let (mut ui, stack) = mount(&Rc::default());
    settle(&mut ui);
    ui.reveal_child(&stack, "b").unwrap();
    let saved = ui.capture_workspace().unwrap();
    let (mut ui, stack) = mount(&log);
    ui.set_visible(&stack, false).unwrap();
    assert!(ui.restore_workspace(&saved).unwrap().is_complete());
    let _ = ui.reveal_child(&stack, "c");
    ui.set_visible(&stack, true).unwrap();
    for _ in 0..3 {
        settle(&mut ui);
    }
    assert_eq!(*log.borrow(), [Some("b".to_owned()), Some("c".to_owned())]);
}

/// Visit the mounted tree on each page. Snapshot before focusing so that
/// scrolling a virtual list cannot keep generating new targets.
#[test]
#[ignore = "full gallery keyboard focus sweep"]
fn every_gallery_focus_target_omits_the_inner_focus_stroke() {
    let (mut ui, root) = mounted();
    let marker = Color::from_srgb8(13, 253, 71, 255);
    let mut total = 0;
    for mode in [ThemeMode::Light, ThemeMode::Dark] {
        ui.theme().set_mode(mode).unwrap();
        ui.theme()
            .set_color(mode, ColorRole::FocusRingContrast, marker)
            .unwrap();
        for key in page_keys(&ui, &root) {
            open(&mut ui, &root, &key);
            let mut queue = vec![root.clone()];
            let mut targets = Vec::new();
            while let Some(id) = queue.pop() {
                if !id.is_visible() {
                    continue;
                }
                queue.extend(ui.children(&id).unwrap());
                if ui.can_focus(&id).unwrap() {
                    targets.push(id);
                }
            }
            let mut checked = 0;
            for id in targets {
                if !ui.can_focus(&id).unwrap() {
                    continue;
                }
                ui.reveal(&id).unwrap();
                ui.flush(ui.now()).unwrap();
                if !ui.can_focus(&id).unwrap() {
                    continue;
                }
                ui.focus(&id).unwrap();
                ui.flush(ui.now()).unwrap();
                let scene = ui.paint().unwrap();
                assert!(!scene.commands().iter().any(|cmd| matches!(cmd,
                    DrawCommand::DrawShape {border:Some(b), ..} if b.paint()==pert_ui::Paint::Solid(marker)
                )), "{mode:?} {key} {:?}", ui.key(&id));
                checked += 1;
            }
            assert!(checked > 0, "{mode:?} {key}");
            total += checked;
            eprintln!("{mode:?} {key} checked {checked} targets");
        }
    }
    eprintln!("Checked {total} focus targets");
}
