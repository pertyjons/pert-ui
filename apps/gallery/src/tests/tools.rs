//! Theme, workspace, profiler and debug overlay examples.
use super::support::*;
use pert_ui::prelude::*;
use pert_ui::testing::*;
#[cfg(debug_assertions)]
use pert_ui::{DebugOverlay, ValidationCode};
use pert_ui::{Palette, TextEditError, ThemeMode, Workspace};
use readable::{assert_highlight_differs, assert_readable, contrast};

#[path = "../../../../crates/ui/tests/presentation/readable.rs"]
mod readable;

#[test]
fn reset_sun_gradient_fill_follows_hover_and_keyboard_focus() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "gradients");
    let change = find(&ui, &root, "next-sky");
    let reset = find(&ui, &root, "reset-sun");
    ui.focus(&change).unwrap();
    settle(&mut ui);
    let face = |ui: &mut Runtime| {
        let frame = pert_ui::cpu::CpuRenderer::new()
            .render(&ui.paint().unwrap())
            .unwrap();
        let bounds = ui.bounds(&reset).unwrap().unwrap();
        // Inside the border and above the caption.
        let y = (bounds.y() + 6.) as usize;
        [0.2, 0.8].map(|fraction| {
            let x = (bounds.x() + bounds.width() * fraction) as usize;
            let i = 4 * (y * frame.width() as usize + x);
            <[u8; 3]>::try_from(&frame.pixels()[i..i + 3]).unwrap()
        })
    };
    ui.focus(&change).unwrap();
    settle(&mut ui);
    let resting = face(&mut ui);
    assert_eq!(resting[0], resting[1]);
    let (x, y) = center_of(&ui, &reset);
    pointer_at(&mut ui, x, y, pert_ui::PointerKind::Move);
    let hover = face(&mut ui);
    assert!(hover[0][0] > hover[1][0] + 15);
    assert!(hover[1][1] > hover[0][1] + 10);
    pointer_at(&mut ui, 0., 0., pert_ui::PointerKind::Move);
    assert_eq!(face(&mut ui), resting);
    press(&mut ui, KeyCode::Tab);
    assert_eq!(ui.focused(), Some(reset.clone()));
    let focused = face(&mut ui);
    assert!(focused[0][1] > focused[1][1] + 10);
    assert!(focused[1][0] > focused[0][0] + 10);
    pointer_at(&mut ui, x, y, pert_ui::PointerKind::Move);
    let hover_focused = face(&mut ui);
    assert!(hover_focused[0][0] > hover_focused[1][0] + 15);
    pointer_at(&mut ui, 0., 0., pert_ui::PointerKind::Move);
    assert_eq!(face(&mut ui), focused);
    press(&mut ui, KeyCode::Tab);
    assert_eq!(face(&mut ui), resting);
}

#[test]
fn gradient_gallery_controls_change_the_rendered_landscape() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "gradients");
    let theme = ui.theme();
    let mode = theme.mode().unwrap();
    let group = pert_ui::PaintGroup::ControlSurface;
    for (key, installed) in [
        ("apply-control-theme", true),
        ("reset-control-theme", false),
    ] {
        let control = find(&ui, &root, key);
        click(&mut ui, &control);
        assert_eq!(
            theme.group_paint_override(mode, group).unwrap().is_some(),
            installed
        );
    }
    let button = find(&ui, &root, "next-sky");
    let slider = find(&ui, &root, "sun-position");
    let landscape = find(&ui, &root, "landscape");
    ui.focus(&slider).unwrap();
    // The control-surface card sits below the scene, so bring the scene back.
    assert!(ui.reveal(&landscape).unwrap().is_revealed());
    settle(&mut ui);
    let sample = |ui: &mut Runtime, x: f32, y: f32| {
        let frame = pert_ui::cpu::CpuRenderer::new()
            .render(&ui.paint().unwrap())
            .unwrap();
        let bounds = ui.bounds(&landscape).unwrap().unwrap();
        let col = (bounds.x() + x * bounds.width()) as usize;
        let row = (bounds.y() + y * bounds.height()) as usize;
        let index = (row * frame.width() as usize + col) * 4;
        <[u8; 4]>::try_from(&frame.pixels()[index..index + 4]).unwrap()
    };
    let initial = sample(&mut ui, 0.5, 0.1);
    click(&mut ui, &button);
    assert_eq!(text(&ui, "sky-name"), ["Arctic fjord"]);
    assert_ne!(sample(&mut ui, 0.5, 0.1), initial);
    click(&mut ui, &button);
    assert_eq!(text(&ui, "sky-name"), ["Moonrise"]);
    click(&mut ui, &button);
    assert_eq!(sample(&mut ui, 0.5, 0.1), initial);
    let previous_sun = sample(&mut ui, 0.637, 0.266);
    let rail = ui.bounds(&slider).unwrap().unwrap();
    pointer_click(
        &mut ui,
        Point::new(
            rail.x() + rail.width() * 0.2,
            rail.y() + rail.height() * 0.5,
        )
        .unwrap(),
    );
    settle(&mut ui);
    assert_ne!(sample(&mut ui, 0.637, 0.266), previous_sun);
    let reset = find(&ui, &root, "reset-sun");
    click(&mut ui, &reset);
    assert_eq!(sample(&mut ui, 0.637, 0.266), previous_sun);
    assert!(
        ui.paint()
            .unwrap()
            .commands()
            .iter()
            .any(|command| matches!(command,
                pert_ui::DrawCommand::DrawShape{ fill:None, border:Some(border), .. }
                if matches!(border.paint(),pert_ui::Paint::Gradient(_))
            ))
    );
    ui.set_viewport(pert_ui::Viewport::new(320., 640., 1.25).unwrap())
        .unwrap();
    settle(&mut ui);
    assert!(
        ui.validation_report().issues.is_empty(),
        "{:?}",
        ui.validation_report().issues
    );
}

#[test]
fn live_paint_readout_changes_only_on_request() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "live");
    let reset = find(&ui, &root, "clear-live-profile");
    let read = find(&ui, &root, "read-paints");
    let control = find(&ui, &root, "static-0000");
    ui.paint().unwrap();
    ui.set_profiling(false).unwrap();
    click(&mut ui, &reset);
    ui.paint().unwrap();
    assert!(ui.profile().enabled);
    click(&mut ui, &read);
    let initial = text(&ui, "paint-counts");
    assert!(initial[0].ends_with("Checkboxes 0"), "{initial:?}");
    ui.focus(&control).unwrap();
    press(&mut ui, KeyCode::Space);
    ui.paint().unwrap();
    assert_eq!(text(&ui, "paint-counts"), initial);
    click(&mut ui, &read);
    assert!(text(&ui, "paint-counts")[0].ends_with("Checkboxes 1"));
    assert!(ui.next_deadline().is_none());
}

#[test]
fn profiler_controls_capture_pause_clear_and_do_not_poll() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "profiling");
    let refresh = find(&ui, &root, "refresh-profile");
    click(&mut ui, &refresh);
    assert!(text(&ui, "profile-report")[0].starts_with("Recording"));
    assert_eq!(text(&ui, "heading-4"), ["Total ms"]);
    let table = find(&ui, &root, "profile-grid");
    let bar = find(&ui, &table, "bar-0");
    assert!(ui.bounds(&bar).unwrap().unwrap().width() > 0.);
    let pause = find(&ui, &root, "disable-profile");
    click(&mut ui, &pause);
    let snapshot = ui.profile();
    assert!(!snapshot.enabled);
    assert!(text(&ui, "profile-report")[0].starts_with("Paused"));
    let first = &snapshot.stats[0];
    assert_eq!(text(&ui, "operation-0"), [format!("{:?}", first.operation)]);
    assert_eq!(
        text(&ui, "self-0"),
        [format!("{:.3}", first.self_time.as_secs_f64() * 1000.)]
    );
    let clear = find(&ui, &root, "clear-profile");
    click(&mut ui, &clear);
    assert!(ui.profile().stats.is_empty());
    assert!(!text(&ui, "profile-empty").is_empty());
    assert!(text(&ui, "operation-0").is_empty());
    let enable = find(&ui, &root, "enable-profile");
    click(&mut ui, &enable);
    assert!(ui.profile().enabled);
    assert!(ui.next_deadline().is_none());
    ui.paint().unwrap();
}

#[test]
fn the_profiler_refreshes_only_when_it_is_the_page_shown() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "profiling");
    assert_eq!(text(&ui, "heading-4"), ["Total ms"]);
    let clear = find(&ui, &root, "clear-profile");
    click(&mut ui, &clear);
    let cleared = text(&ui, "profile-report");
    // Leaving the category and opening another page in it selects the
    // category, which remembers the profiler, before the page.
    open(&mut ui, &root, "buttons");
    open(&mut ui, &root, "overlay");
    assert_eq!(text(&ui, "profile-report"), cleared);
    // Coming back reads a fresh snapshot of the work done meanwhile.
    open(&mut ui, &root, "profiling");
    assert_ne!(text(&ui, "profile-report"), cleared);
}

#[test]
fn gallery_theme_controls_switch_modes_and_preserve_overrides() {
    let (mut ui, root) = mounted();
    // Start focused: choosing a setting returns focus to where it was, and with
    // nothing focused the titles would keep it.
    ui.focus(&find(&ui, &root, "page-tree")).unwrap();
    settle(&mut ui);
    ui.paint().unwrap();
    choose_setting(&mut ui, 0, 1);
    assert_eq!(ui.theme().mode().unwrap(), ThemeMode::Light);
    open(&mut ui, &root, "theme-presets");
    ui.paint().unwrap();
    let view = page(&ui, &root, "theme-presets");
    let apply = find(&ui, &view, "studio-code");
    click(&mut ui, &apply);
    let palette = ui.theme().palette(ThemeMode::Light).unwrap();
    assert_ne!(palette, Palette::light());
    choose_setting(&mut ui, 0, 0);
    assert_eq!(
        ui.theme().palette(ThemeMode::Dark).unwrap(),
        Palette::dark()
    );
    choose_setting(&mut ui, 0, 1);
    assert_eq!(ui.theme().palette(ThemeMode::Light).unwrap(), palette);
    let reset = find(&ui, &view, "reset-mode");
    click(&mut ui, &reset);
    assert_eq!(
        ui.theme().palette(ThemeMode::Light).unwrap(),
        Palette::light()
    );
    // Exercise every actual page in light mode as well as the default dark pass.
    for key in page_keys(&ui, &root) {
        open(&mut ui, &root, &key);
        assert!(!ui.paint().unwrap().masks().is_empty());
        assert!(ui.validation_report().issues.is_empty());
    }
    assert!(ui.next_deadline().is_none());
    assert!(!ui.needs_paint());
}

#[test]
fn gallery_seed_presets_seed_both_palettes_and_blue_restores_them() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "theme-presets");
    ui.paint().unwrap();
    let red = find(&ui, &root, "seed-red");
    let look = ui.theme().theme_binding().unwrap();
    let revision = look.revision();
    click(&mut ui, &red);
    assert_eq!(look.revision(), revision + 1, "both modes in one change");
    for (mode, built_in) in [
        (ThemeMode::Dark, Palette::dark()),
        (ThemeMode::Light, Palette::light()),
    ] {
        let palette = ui.theme().palette(mode).unwrap();
        assert_ne!(palette, built_in);
        let [red, green, blue, _] = palette.color(ColorRole::Primary).channels();
        assert!(
            red > green && red > blue,
            "{mode:?} accent follows the red seed"
        );
    }
    assert!(!ui.paint().unwrap().masks().is_empty());
    let blue = find(&ui, &root, "seed-blue");
    click(&mut ui, &blue);
    assert_eq!(
        ui.theme().palette(ThemeMode::Dark).unwrap(),
        Palette::dark()
    );
    assert_eq!(
        ui.theme().palette(ThemeMode::Light).unwrap(),
        Palette::light()
    );
    assert!(ui.validation_report().issues.is_empty());
}

#[test]
fn gallery_seed_pickers_apply_a_chosen_primary_and_an_optional_secondary() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "theme-presets");
    ui.paint().unwrap();
    let secondary_disabled = |ui: &Runtime| {
        ui.inspect()
            .components
            .into_iter()
            .find(|component| {
                component.key == "swatch"
                    && component
                        .path
                        .as_ref()
                        .is_some_and(|path| path.iter().any(|segment| segment == "secondary-seed"))
            })
            .and_then(|component| component.details.semantics)
            .map(|semantics| semantics.disabled)
    };
    assert_eq!(secondary_disabled(&ui), Some(true));
    // Turn the primary seed's hue to red, keeping its saturation and value.
    let primary = find(&ui, &root, "primary-seed");
    let swatch = ui.find_descendant(&primary, "swatch").unwrap().unwrap();
    click(&mut ui, &swatch);
    let hue = ui.find_descendant(&primary, "hue").unwrap().unwrap();
    ui.focus(&hue).unwrap();
    press(&mut ui, KeyCode::Home);
    press(&mut ui, KeyCode::Escape);
    settle(&mut ui);
    let primary_only =
        [ThemeMode::Dark, ThemeMode::Light].map(|mode| ui.theme().palette(mode).unwrap());
    for palette in &primary_only {
        let [red, green, blue, _] = palette.color(ColorRole::Primary).channels();
        assert!(red > green && red > blue, "the accent follows the red seed");
    }
    // The secondary seed starts at the built-in dark Secondary, so seeding
    // with it keeps that accent instead of rotating it with the primary.
    let toggle = find(&ui, &root, "use-secondary");
    ui.focus(&toggle).unwrap();
    press(&mut ui, KeyCode::Space);
    settle(&mut ui);
    assert_eq!(secondary_disabled(&ui), Some(false));
    let dark = ui.theme().palette(ThemeMode::Dark).unwrap();
    assert_ne!(dark, primary_only[0]);
    assert_eq!(
        dark.color(ColorRole::Primary),
        primary_only[0].color(ColorRole::Primary)
    );
    assert_ne!(
        dark.color(ColorRole::Secondary),
        primary_only[0].color(ColorRole::Secondary)
    );
    assert!(ui.validation_report().issues.is_empty());
    assert!(ui.next_deadline().is_none());
}

#[test]
fn the_gallery_captures_and_restores_its_own_arrangement() {
    let (mut ui, _) = mounted();
    let workspace = ui.capture_workspace().unwrap();
    assert_eq!(
        Workspace::decode(&workspace.encode()).unwrap(),
        workspace,
        "the gallery's own document round trips",
    );
    let report = ui.restore_workspace(&workspace).unwrap();
    assert!(report.is_complete(), "{report:?}");
    settle(&mut ui);
    assert_eq!(
        ui.capture_workspace().unwrap(),
        workspace,
        "restoring a capture of the current arrangement changes nothing",
    );
}

/// Keys the library creates for its own structure, none of which this gallery
/// uses as a key of its own. None may appear in a workspace path: a document
/// that carried them would be invalidated by an ordinary refactor inside a
/// container, and the chain of anchors, panels and viewports around a deeply
/// nested view pushes paths toward their byte limit. A page that legitimately
/// wants one of these words as its key removes it from this list.
///
/// `dialog` is not among them: a `Dialog` documents that segment as the
/// address of its content, so content with workspace state, such as the file
/// dialog's browser, carries it.
const INTERNAL_KEYS: [&str; 15] = [
    "anchor",
    "popup",
    "surface",
    "panel",
    "toasts",
    "branch",
    "confirmation",
    "group-content",
    "fixed-viewport",
    "regions",
    "lone-region",
    "shell-viewport",
    "tab-viewport",
    "empty",
    "custom",
];

#[test]
fn no_library_internal_key_reaches_a_workspace_path() {
    let (ui, _) = mounted();
    let workspace = ui.capture_workspace().unwrap();
    let mut longest = 0;
    for (path, _) in workspace.entries() {
        longest = longest.max(path.to_string().len());
        for segment in path.segments() {
            assert!(
                !INTERNAL_KEYS.contains(&segment) && !segment.starts_with("split-"),
                "internal key `{segment}` in {path}",
            );
        }
    }
    // Paths are bounded by Workspace::MAX_PATH_BYTES, and a capture fails
    // entirely when one exceeds it. The gallery is a deep tree; keeping its
    // longest path at less than half the limit is the margin an ordinary
    // application should have.
    assert!(longest < 256, "longest workspace path is {longest} bytes");
}

#[test]
fn workspace_opens_with_the_full_document_and_restores_only_the_visible_edit() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "workspace");
    let workspace = page(&ui, &root, "workspace");
    let document = find(&ui, &workspace, "document");
    let bytes = |ui: &Runtime| {
        let id = ui.inspection_id(&document).unwrap();
        let item = ui
            .inspect()
            .components
            .into_iter()
            .find(|c| c.id == id)
            .unwrap();
        let InspectValue::Number(n) = item.details.properties["bytes"] else {
            panic!("missing document size")
        };
        n as usize
    };
    let original = bytes(&ui);
    assert!(original > TextEditError::MAX_TEXT_BYTES);
    assert!(text(&ui, "workspace-status")[0].contains(&format!("{original} bytes")));
    let sample = find(&ui, &workspace, "workspace-sample");
    let tabs = find(&ui, &sample, "left");
    let second = ui
        .inspection_id(&find(&ui, &sample, "second-body"))
        .unwrap();
    let on_second = |ui: &Runtime| {
        ui.inspect()
            .components
            .iter()
            .any(|c| c.id == second && c.visible)
    };
    select(&mut ui, &tabs, 1);
    assert!(on_second(&ui));
    let restore = find(&ui, &workspace, "restore");
    click(&mut ui, &restore);
    settle(&mut ui);
    assert!(text(&ui, "workspace-status")[0].contains("rejected 0"));

    assert!(!on_second(&ui));
    ui.focus(&document).unwrap();
    ui.text_input("invalid").unwrap();
    settle(&mut ui);
    open(&mut ui, &root, "buttons");
    open(&mut ui, &root, "workspace");
    assert_eq!(bytes(&ui), original + 7);
    click(&mut ui, &restore);
    settle(&mut ui);
    assert!(text(&ui, "workspace-status")[0].starts_with("Document rejected"));

    let capture = find(&ui, &workspace, "capture");
    click(&mut ui, &capture);
    settle(&mut ui);
    assert!(text(&ui, "workspace-status")[0].contains(&format!("{} bytes", bytes(&ui))));
    click(&mut ui, &restore);
    settle(&mut ui);
    let status = text(&ui, "workspace-status").join(" ");
    assert!(
        status.starts_with("Applied ") && status.contains("rejected 0"),
        "{status}"
    );
}

#[cfg(debug_assertions)]
#[test]
fn the_debug_overlay_page_marks_its_broken_sample_and_costs_no_frames() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "overlay");
    let clean = ui.paint().unwrap().commands().len();

    // Settings › Debug overlay › Validation issues, through the keyboard.
    choose_setting(&mut ui, 3, 1);
    assert_eq!(ui.debug_overlay(), DebugOverlay::Issues);
    assert!(ui.needs_paint(), "a changed overlay repaints once");
    assert_eq!(ui.paint().unwrap().commands().len(), clean);
    assert!(!ui.needs_paint());

    let toggle = find(&ui, &root, "break");
    ui.focus(&toggle).unwrap();
    press(&mut ui, KeyCode::Space);
    let mut codes: Vec<_> = ui
        .validation_report()
        .issues
        .iter()
        .map(|issue| issue.code)
        .collect();
    codes.sort();
    assert_eq!(
        codes,
        [
            ValidationCode::UnexpectedOverlap,
            ValidationCode::EscapesParent
        ]
    );
    let marked = ui.validation_report().markers.len();
    assert_eq!(marked, 3, "First, Second and Third");
    let broken = ui.paint().unwrap().commands().len();
    assert!(
        broken >= clean + marked * 4,
        "{broken} commands, {clean} clean"
    );
    assert!(!ui.needs_paint());
    assert!(ui.next_deadline().is_none(), "marks schedule nothing");

    press(&mut ui, KeyCode::Space);
    assert!(ui.validation_report().issues.is_empty());
    ui.paint().unwrap();
    choose_setting(&mut ui, 3, 0);
    assert_eq!(ui.debug_overlay(), DebugOverlay::Off);
}

/// Presses, drags through `path` and releases, in a component's own pixels.
fn drag(ui: &mut Runtime, id: &WidgetId, path: &[[f32; 2]]) {
    ui.paint().unwrap();
    let origin = ui.bounds(id).unwrap().unwrap();
    let mut send = |at: [f32; 2], kind| {
        let point = Point::new(origin.x() + at[0], origin.y() + at[1]).unwrap();
        Driver::new(ui).pointer(point, kind).unwrap();
        settle(ui);
    };
    send(path[0], PointerKind::Move);
    send(path[0], PointerKind::Press(PointerButton::Primary));
    for at in &path[1..] {
        send(*at, PointerKind::Move);
    }
    let last = path[path.len() - 1];
    send(last, PointerKind::Release(PointerButton::Primary));
}
fn tall(ui: &mut Runtime) {
    ui.set_viewport(Viewport::new(1280., 1400., 1.).unwrap())
        .unwrap();
    settle(ui);
}

#[test]
fn ready_made_themes_apply_across_pages_and_undo_returns_to_the_previous_one() {
    use pert_ui::PaintGroup::{ControlSurface, HeaderSurface};
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "theme-presets");
    let view = page(&ui, &root, "theme-presets");
    let theme = ui.theme();
    let activate = |ui: &mut Runtime, key| {
        let button = find(ui, &view, key);
        click(ui, &button);
    };
    let finishes = |mode| {
        [ControlSurface, HeaderSurface]
            .map(|group| theme.group_paint_override(mode, group).unwrap().is_some())
    };
    activate(&mut ui, "studio-aqua");
    assert_eq!(theme.mode().unwrap(), ThemeMode::Light);
    assert_eq!(finishes(ThemeMode::Light), [true, true]);
    let aqua = theme.palette(ThemeMode::Light).unwrap();
    assert_eq!(aqua.color(ColorRole::Button).to_hex(), "#96cefa");
    activate(&mut ui, "studio-dracula");
    assert_eq!(theme.mode().unwrap(), ThemeMode::Dark);
    let dracula = theme.palette(ThemeMode::Dark).unwrap();
    assert_eq!(dracula.color(ColorRole::Background).to_hex(), "#282a36");
    assert_eq!(finishes(ThemeMode::Light), [true, true]);
    activate(&mut ui, "studio-code");
    assert_eq!(finishes(ThemeMode::Light), [false, false]);
    // Undo walks back through the themes and shows the mode each changed.
    activate(&mut ui, "undo");
    assert_eq!(theme.mode().unwrap(), ThemeMode::Dark);
    assert_eq!(theme.palette(ThemeMode::Light).unwrap(), aqua);
    assert_eq!(finishes(ThemeMode::Light), [true, true]);
    activate(&mut ui, "undo");
    assert_eq!(theme.palette(ThemeMode::Dark).unwrap(), Palette::dark());
    assert_eq!(theme.palette(ThemeMode::Light).unwrap(), aqua);
    activate(&mut ui, "redo");
    assert_eq!(theme.palette(ThemeMode::Dark).unwrap(), dracula);
    activate(&mut ui, "reset-mode");
    let mode = theme.mode().unwrap();
    assert_eq!(
        theme.palette(mode).unwrap(),
        match mode {
            ThemeMode::Dark => Palette::dark(),
            ThemeMode::Light => Palette::light(),
        }
    );
    assert!(ui.validation_report().issues.is_empty());
}

/// The ready-made themes keep every rule the built-in palettes keep, and what
/// their own rows, fields and focus ring need besides.
#[test]
fn ready_made_themes_keep_text_readable_and_fills_apart() {
    use ColorRole::*;
    for theme in crate::pages::tools::theme_studio::ready_made().unwrap() {
        let ratio =
            |a, b| contrast(theme.palette.color(a), theme.palette.color(b)).expect("opaque");
        assert_readable(theme.name, &theme.palette).unwrap();
        assert_highlight_differs(theme.name, &theme.palette);
        for (over, under) in [
            (Selection, Surface),
            (SelectionFocused, Surface),
            (Selection, SurfaceContainer),
            (Button, Surface),
            (ButtonHover, Button),
            (TabSelected, Tab),
        ] {
            let ratio = ratio(over, under);
            assert!(
                ratio > 1.07,
                "{} {over:?} on {under:?}: {ratio:.2}",
                theme.name
            );
        }
        // A pressed button and a toggle that is on have the accent as fill.
        let ring = ratio(FocusRing, Primary);
        assert!(ring >= 1.5, "{} ring on the accent: {ring:.2}", theme.name);
        // The built-in palettes do not keep these; TODO.md records it.
        if ["studio-dark", "studio-light"].contains(&theme.key) {
            continue;
        }
        let marked = ratio(TextSelection, SurfaceHover);
        assert!(
            marked > 1.2,
            "{} selected text in a hovered field: {marked:.2}",
            theme.name
        );
        // File errors and the tracker's columns are status text on rows.
        for ink in [Error, Warning, Success, Info, Muted] {
            for fill in [
                Background,
                Surface,
                SurfaceHover,
                Selection,
                SelectionFocused,
            ] {
                let ratio = ratio(ink, fill);
                assert!(
                    ratio >= 4.5,
                    "{} {ink:?} on {fill:?}: {ratio:.2}",
                    theme.name
                );
            }
        }
    }
}

#[test]
fn the_fill_editor_shows_the_chosen_surface_and_edits_it_at_once() {
    use pert_ui::{PaintGroup, PaintRole, ThemePaintGeometry};
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "theme-editor");
    tall(&mut ui);
    let view = page(&ui, &root, "theme-editor");
    let theme = ui.theme();
    let mode = ThemeMode::Dark;
    let press_key = |ui: &mut Runtime, key: &str| {
        let button = find(ui, &view, key);
        click(ui, &button);
    };
    let family = || {
        theme
            .group_paint_override(mode, PaintGroup::ControlSurface)
            .unwrap()
    };
    let own = |role| theme.paint_override(mode, role).unwrap();
    // A look applies to the family that is chosen from the start.
    press_key(&mut ui, "quick-raised");
    let raised = family().expect("the family follows the look");
    assert_eq!(text(&ui, "editing-target"), ["Buttons & choices"]);
    // Choosing a state shows its inherited fill without changing anything.
    press_key(&mut ui, "surface-ButtonFrameHover");
    assert_eq!(text(&ui, "editing-target"), ["Button · hovered"]);
    assert_eq!(own(PaintRole::ButtonFrameHover), None);
    assert_eq!(family().as_ref(), Some(&raised));
    // Its first edit gives it a fill of its own and leaves the family alone.
    press_key(&mut ui, "quick-sheen");
    let sheen = own(PaintRole::ButtonFrameHover).expect("its own fill");
    assert_ne!(sheen, raised);
    assert_eq!(family().as_ref(), Some(&raised));
    // Another surface and back: the editor shows what the theme holds.
    press_key(&mut ui, "surface-ButtonFrame");
    press_key(&mut ui, "surface-ButtonFrameHover");
    press_key(&mut ui, "reverse-stops");
    let reversed = own(PaintRole::ButtonFrameHover).unwrap();
    assert_eq!(reversed.geometry(), sheen.geometry());
    assert_eq!(reversed.stops().len(), sheen.stops().len());
    press_key(&mut ui, "undo");
    assert_eq!(own(PaintRole::ButtonFrameHover), Some(sheen.clone()));
    // Automatic follows the family again, and the ramp waits for its return.
    let kind = find(&ui, &view, "fill-kind");
    let choose = |ui: &mut Runtime, steps: usize| {
        ui.focus(&kind).unwrap();
        press(ui, KeyCode::Home);
        for _ in 0..steps {
            press(ui, KeyCode::ArrowRight);
        }
    };
    choose(&mut ui, 0);
    assert_eq!(own(PaintRole::ButtonFrameHover), None);
    choose(&mut ui, 2);
    assert_eq!(
        own(PaintRole::ButtonFrameHover).unwrap().geometry(),
        sheen.geometry()
    );
    // A radial fill keeps the colors.
    choose(&mut ui, 3);
    let radial = own(PaintRole::ButtonFrameHover).unwrap();
    assert!(matches!(
        radial.geometry(),
        ThemePaintGeometry::Radial { .. }
    ));
    assert_eq!(radial.stops(), sheen.stops());
    assert!(ui.validation_report().issues.is_empty());
    assert!(ui.next_deadline().is_none());
}

#[test]
fn dragging_handles_changes_the_fill_as_one_undo_step() {
    use pert_ui::{PaintGroup, ThemePaintGeometry};
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "theme-editor");
    tall(&mut ui);
    let view = page(&ui, &root, "theme-editor");
    let theme = ui.theme();
    let family = || {
        theme
            .group_paint_override(ThemeMode::Dark, PaintGroup::ControlSurface)
            .unwrap()
            .expect("a family fill")
    };
    let raised = find(&ui, &view, "quick-raised");
    click(&mut ui, &raised);
    let before = family();
    // The color bar: drag the last stop to the middle, in several moves.
    let bar = find(&ui, &view, "color-bar");
    ui.paint().unwrap();
    let size = ui.bounds(&bar).unwrap().unwrap();
    let (left, width) = (12., size.width() - 24.);
    drag(
        &mut ui,
        &bar,
        &[
            [left + width, 40.],
            [left + 0.75 * width, 40.],
            [left + 0.5 * width, 40.],
        ],
    );
    assert_eq!(family().stops()[1].0, 0.5);
    assert_eq!(family().stops()[1].1, before.stops()[1].1);
    // Pressing an empty part adds a color, Delete removes it, two always stay.
    drag(&mut ui, &bar, &[[left + 0.9 * width, 16.]]);
    assert_eq!(family().stops().len(), 3);
    assert!((family().stops()[2].0 - 0.9).abs() < 0.01);
    press(&mut ui, KeyCode::Delete);
    press(&mut ui, KeyCode::Delete);
    assert_eq!(family().stops().len(), 2);
    // Each of those was one step.
    let undo = find(&ui, &view, "undo");
    click(&mut ui, &undo);
    assert_eq!(family().stops().len(), 3);
    click(&mut ui, &undo);
    assert_eq!(family().stops().len(), 2);
    click(&mut ui, &undo);
    assert_eq!(family(), before);
    // The canvas: aim the ramp by its end handle.
    let canvas = find(&ui, &view, "paint-canvas");
    ui.paint().unwrap();
    let size = ui.bounds(&canvas).unwrap().unwrap();
    let (right, bottom) = (size.width() - 14., size.height() - 14.);
    drag(
        &mut ui,
        &canvas,
        &[[14., bottom], [300., 60.], [right, bottom]],
    );
    let aimed = |paint: &pert_ui::ThemePaint| match paint.geometry() {
        ThemePaintGeometry::Linear { start, end } => [start, end]
            .map(|point| [point.x().fraction(), point.y().fraction()].map(|v| (v * 100.).round())),
        other => panic!("expected a linear fill, not {other:?}"),
    };
    assert_eq!(aimed(&family()), [[0., 0.], [100., 100.]]);
    // Arrow keys move the chosen handle without the pointer.
    press(&mut ui, KeyCode::ArrowLeft);
    assert_eq!(aimed(&family())[1], [99., 100.]);
    // Escape takes an unfinished drag back and keeps what could be redone.
    click(&mut ui, &undo);
    let redo = find(&ui, &view, "redo");
    ui.focus(&canvas).unwrap();
    settle(&mut ui);
    let kept = family();
    let at = |x: f32, y: f32| Point::new(size.x() + x, size.y() + y).unwrap();
    let send = |ui: &mut Runtime, point, kind| {
        Driver::new(ui).pointer(point, kind).unwrap();
        settle(ui);
    };
    send(&mut ui, at(14., 14.), PointerKind::Move);
    send(
        &mut ui,
        at(14., 14.),
        PointerKind::Press(PointerButton::Primary),
    );
    send(&mut ui, at(200., 40.), PointerKind::Move);
    assert_ne!(family(), kept);
    press(&mut ui, KeyCode::Escape);
    assert_eq!(family(), kept);
    send(
        &mut ui,
        at(200., 40.),
        PointerKind::Release(PointerButton::Primary),
    );
    assert_eq!(family(), kept);
    // So does losing the component's input, here by leaving the page.
    send(&mut ui, at(14., 14.), PointerKind::Move);
    send(
        &mut ui,
        at(14., 14.),
        PointerKind::Press(PointerButton::Primary),
    );
    send(&mut ui, at(200., 40.), PointerKind::Move);
    assert_ne!(family(), kept);
    open(&mut ui, &root, "theme-palette");
    assert_eq!(family(), kept);
    open(&mut ui, &root, "theme-editor");
    click(&mut ui, &redo);
    assert_ne!(family(), kept, "the redo step survived both drags");
    assert!(ui.validation_report().issues.is_empty());
}

#[test]
fn a_pinned_handle_moves_from_where_it_is() {
    use pert_ui::{PaintGroup, ThemePaintGeometry};
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "theme-editor");
    tall(&mut ui);
    let view = page(&ui, &root, "theme-editor");
    let theme = ui.theme();
    let radius = || {
        let paint = theme
            .group_paint_override(ThemeMode::Dark, PaintGroup::ControlSurface)
            .unwrap()
            .unwrap();
        let ThemePaintGeometry::Radial { radii, .. } = paint.geometry() else {
            panic!("expected a radial fill");
        };
        radii.y().fraction()
    };
    let spot = find(&ui, &view, "quick-spot");
    click(&mut ui, &spot);
    let before = radius();
    // The vertical radius lies below the preview and waits at its edge.
    let canvas = find(&ui, &view, "paint-canvas");
    ui.paint().unwrap();
    let size = ui.bounds(&canvas).unwrap().unwrap();
    let (x, y) = (size.width() / 2., size.height() - 5.);
    drag(&mut ui, &canvas, &[[x, y], [x + 40., y]]);
    assert!((radius() - before).abs() < 1e-4, "{before} {}", radius());
    let tenth = 0.1 * (size.height() - 28.);
    drag(&mut ui, &canvas, &[[x, y], [x, y - tenth]]);
    assert!(
        (radius() - (before - 0.1)).abs() < 1e-3,
        "{before} {}",
        radius()
    );
}

#[test]
fn undo_restores_only_what_a_step_changed_and_where_it_is_seen() {
    use pert_ui::{Density, PaintGroup};
    let (mut ui, root) = mounted();
    let theme = ui.theme();
    let family = |mode| {
        theme
            .group_paint_override(mode, PaintGroup::ControlSurface)
            .unwrap()
    };
    // A preset that only switches the mode is a step too.
    open(&mut ui, &root, "theme-presets");
    let presets = page(&ui, &root, "theme-presets");
    let light = find(&ui, &presets, "studio-light");
    let undo = find(&ui, &presets, "undo");
    let redo = find(&ui, &presets, "redo");
    click(&mut ui, &light);
    assert_eq!(theme.mode().unwrap(), ThemeMode::Light);
    click(&mut ui, &undo);
    assert_eq!(theme.mode().unwrap(), ThemeMode::Dark);
    // A change made past the editor survives an undo of something else.
    let red = find(&ui, &presets, "seed-red");
    click(&mut ui, &red);
    let past = pert_ui::ThemePaint::solid(ColorRole::Primary);
    theme
        .set_group_paint(ThemeMode::Dark, PaintGroup::ControlSurface, past.clone())
        .unwrap();
    settle(&mut ui);
    click(&mut ui, &undo);
    assert_eq!(theme.palette(ThemeMode::Dark).unwrap(), Palette::dark());
    assert_eq!(family(ThemeMode::Dark), Some(past));
    // Redo shows the mode the step was made in, wherever undo was pressed.
    let dracula = find(&ui, &presets, "studio-dracula");
    click(&mut ui, &dracula);
    theme.set_mode(ThemeMode::Light).unwrap();
    settle(&mut ui);
    click(&mut ui, &undo);
    click(&mut ui, &redo);
    assert_eq!(theme.mode().unwrap(), ThemeMode::Dark);
    // The seeds follow: a second color builds on the restored primary.
    let green = find(&ui, &presets, "seed-green");
    click(&mut ui, &red);
    let primary = || {
        theme
            .palette(ThemeMode::Dark)
            .unwrap()
            .color(ColorRole::Primary)
    };
    let seeded = primary();
    click(&mut ui, &green);
    assert_ne!(primary(), seeded);
    click(&mut ui, &undo);
    let second = find(&ui, &presets, "use-secondary");
    ui.focus(&second).unwrap();
    press(&mut ui, KeyCode::Space);
    assert_eq!(primary(), seeded);
    // Steps in two densities never merge.
    open(&mut ui, &root, "theme-metrics");
    let metrics = page(&ui, &root, "theme-metrics");
    let edit = find(&ui, &metrics, "edit-CornerRadius");
    let radius = |density| {
        theme
            .metrics(density)
            .unwrap()
            .metric(MetricRole::CornerRadius)
    };
    for density in [Density::Standard, Density::Compact] {
        theme.set_density(density).unwrap();
        settle(&mut ui);
        ui.focus(&edit).unwrap();
        press(&mut ui, KeyCode::ArrowUp);
        assert_eq!(radius(density), 5.);
    }
    let undo = find(&ui, &metrics, "undo");
    click(&mut ui, &undo);
    assert_eq!(radius(Density::Compact), 4.);
    assert_eq!(radius(Density::Standard), 5.);
}

#[test]
fn the_fill_editor_follows_other_pages_and_does_not_revive_undone_ramps() {
    use pert_ui::{Gradient, PaintGroup};
    let (mut ui, root) = mounted();
    let theme = ui.theme();
    let family = || {
        theme
            .group_paint_override(ThemeMode::Dark, PaintGroup::ControlSurface)
            .unwrap()
    };
    open(&mut ui, &root, "gradients");
    let raised = find(&ui, &root, "apply-control-theme");
    click(&mut ui, &raised);
    let applied = family().unwrap();
    open(&mut ui, &root, "theme-editor");
    tall(&mut ui);
    let view = page(&ui, &root, "theme-editor");
    let reverse = find(&ui, &view, "reverse-stops");
    click(&mut ui, &reverse);
    let reversed = family().unwrap();
    assert_eq!(reversed.geometry(), applied.geometry());
    assert_eq!(reversed.stops()[0].1, applied.stops()[1].1);
    let undo = find(&ui, &view, "undo");
    click(&mut ui, &undo);
    click(&mut ui, &undo);
    assert_eq!(family(), None);
    let kind = find(&ui, &view, "fill-kind");
    ui.focus(&kind).unwrap();
    press(&mut ui, KeyCode::Home);
    press(&mut ui, KeyCode::ArrowRight);
    press(&mut ui, KeyCode::ArrowRight);
    assert_ne!(family().unwrap().stops(), applied.stops());
    // A full gradient refuses another color and leaves the others in place.
    let bar = find(&ui, &view, "color-bar");
    ui.focus(&bar).unwrap();
    for _ in 0..2 * Gradient::MAX_STOPS {
        press(&mut ui, KeyCode::Enter);
    }
    let full = family().unwrap();
    assert_eq!(full.stops().len(), Gradient::MAX_STOPS);
    ui.paint().unwrap();
    let width = ui.bounds(&bar).unwrap().unwrap().width() - 24.;
    let free = (0..100)
        .map(|n| n as f32 / 100.)
        .find(|at| {
            full.stops()
                .iter()
                .all(|(stop, _)| ((stop - at) * width).abs() > 12.)
        })
        .expect("an empty part of the bar");
    let x = 12. + free * width;
    drag(&mut ui, &bar, &[[x, 16.], [x + 5., 16.]]);
    assert_eq!(family(), Some(full.clone()));
    // A held tile activates once, for the input that pressed it.
    let soft = find(&ui, &view, "quick-soft");
    ui.focus(&soft).unwrap();
    ui.key_input(KeyCode::Space, KeyAction::Press).unwrap();
    settle(&mut ui);
    assert_eq!(family(), Some(full.clone()), "a press activates nothing");
    ui.key_input(KeyCode::Space, KeyAction::Release).unwrap();
    settle(&mut ui);
    assert_ne!(family(), Some(full));
    // Escape takes a press back.
    let soft_fill = family();
    let gloss = find(&ui, &view, "quick-gloss");
    ui.focus(&gloss).unwrap();
    ui.key_input(KeyCode::Space, KeyAction::Press).unwrap();
    press(&mut ui, KeyCode::Escape);
    ui.key_input(KeyCode::Space, KeyAction::Release).unwrap();
    settle(&mut ui);
    assert_eq!(family(), soft_fill);
    // A reset forgets the ramp a detour left, even when it changes nothing.
    click(&mut ui, &gloss);
    let glossy = family().unwrap();
    let choose = |ui: &mut Runtime, steps: usize| {
        ui.focus(&kind).unwrap();
        press(ui, KeyCode::Home);
        for _ in 0..steps {
            press(ui, KeyCode::ArrowRight);
        }
    };
    choose(&mut ui, 2);
    assert_eq!(family(), Some(glossy.clone()));
    choose(&mut ui, 0);
    let reset = find(&ui, &view, "reset-mode");
    click(&mut ui, &reset);
    choose(&mut ui, 2);
    assert_ne!(family().unwrap().stops(), glossy.stops());
}

#[test]
fn a_drag_taken_back_or_returned_to_its_start_leaves_no_trace() {
    use pert_ui::PaintGroup;
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "theme-editor");
    tall(&mut ui);
    let view = page(&ui, &root, "theme-editor");
    let theme = ui.theme();
    let family = || {
        theme
            .group_paint_override(ThemeMode::Dark, PaintGroup::ControlSurface)
            .unwrap()
            .unwrap()
    };
    for key in ["quick-gloss", "quick-raised"] {
        let look = find(&ui, &view, key);
        click(&mut ui, &look);
    }
    let undo = find(&ui, &view, "undo");
    click(&mut ui, &undo);
    let before = family();
    let bar = find(&ui, &view, "color-bar");
    ui.paint().unwrap();
    let bounds = ui.bounds(&bar).unwrap().unwrap();
    let width = bounds.width() - 24.;
    let x = |at: f32| 12. + at * width;
    // Out and back to the start, by the same handle.
    let first = [[x(0.), 40.], [x(0.3), 40.], [x(0.), 40.]];
    drag(&mut ui, &bar, &first);
    assert_eq!(family(), before);
    // Past a neighbor and taken back: the same color is still chosen.
    let send = |ui: &mut Runtime, at: f32, kind| {
        let point = Point::new(bounds.x() + x(at), bounds.y() + 40.).unwrap();
        Driver::new(ui).pointer(point, kind).unwrap();
        settle(ui);
    };
    send(&mut ui, 0., PointerKind::Press(PointerButton::Primary));
    send(&mut ui, 0.8, PointerKind::Move);
    assert_ne!(family(), before);
    assert_eq!(text(&ui, "stop-title"), ["Color 3 of 4"]);
    press(&mut ui, KeyCode::Escape);
    send(&mut ui, 0.8, PointerKind::Release(PointerButton::Primary));
    assert_eq!(family(), before);
    assert_eq!(text(&ui, "stop-title"), ["Color 1 of 4"]);
    let redo = find(&ui, &view, "redo");
    click(&mut ui, &redo);
    assert_ne!(family(), before, "the redo step survived");
}

#[test]
fn a_stop_takes_its_color_from_the_surface_the_palette_or_a_picker() {
    use pert_ui::{PaintGroup, ThemeSourceKind};
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "theme-editor");
    tall(&mut ui);
    let view = page(&ui, &root, "theme-editor");
    let theme = ui.theme();
    let first = || {
        theme
            .group_paint_override(ThemeMode::Dark, PaintGroup::ControlSurface)
            .unwrap()
            .unwrap()
            .stops()[0]
            .1
            .kind()
    };
    let soft = find(&ui, &view, "quick-soft");
    click(&mut ui, &soft);
    // Lightness follows the slider: keys step it and Backspace clears it.
    let tone = find(&ui, &view, "tone");
    ui.focus(&tone).unwrap();
    press(&mut ui, KeyCode::ArrowRight);
    assert_eq!(first(), ThemeSourceKind::Base(0.05));
    press(&mut ui, KeyCode::Backspace);
    assert_eq!(first(), ThemeSourceKind::Base(0.));
    ui.paint().unwrap();
    let width = ui.bounds(&tone).unwrap().unwrap().width();
    drag(&mut ui, &tone, &[[width / 2., 16.], [width - 10., 16.]]);
    assert_eq!(first(), ThemeSourceKind::Base(0.3));
    let from = find(&ui, &view, "color-from");
    ui.focus(&from).unwrap();
    press(&mut ui, KeyCode::ArrowRight);
    assert!(matches!(first(), ThemeSourceKind::Role(_)));
    press(&mut ui, KeyCode::ArrowRight);
    let ThemeSourceKind::Literal(color) = first() else {
        panic!("expected the palette color as a custom one");
    };
    // A custom color starts as what was shown, so nothing jumps.
    assert_eq!(
        color,
        theme
            .palette(ThemeMode::Dark)
            .unwrap()
            .color(ColorRole::Primary)
    );
    assert!(ui.validation_report().issues.is_empty());
}

#[test]
fn every_part_of_the_fill_editor_fits_a_narrow_window() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "theme-editor");
    let view = page(&ui, &root, "theme-editor");
    for (width, scale) in [(1280., 1.), (320., 1.25)] {
        ui.set_viewport(Viewport::new(width, 640., scale).unwrap())
            .unwrap();
        settle(&mut ui);
        for key in ["quick-raised", "quick-spot"] {
            let look = find(&ui, &view, key);
            click(&mut ui, &look);
            for steps in 0..3 {
                let from = find(&ui, &view, "color-from");
                ui.focus(&from).unwrap();
                press(&mut ui, KeyCode::Home);
                for _ in 0..steps {
                    press(&mut ui, KeyCode::ArrowRight);
                }
                let tuning = find(&ui, &view, "fine-tuning");
                click(&mut ui, &tuning);
                ui.paint().unwrap();
                let issues = ui.validation_report().issues;
                assert!(issues.is_empty(), "{key} at {width}: {issues:?}");
            }
        }
        assert!(ui.next_deadline().is_none());
    }
}

#[test]
fn every_surface_shows_its_fill_and_states_can_rejoin_their_family() {
    use pert_ui::{PaintGroup, PaintInspection, PaintRole};
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "theme-editor");
    tall(&mut ui);
    let view = page(&ui, &root, "theme-editor");
    for role in PaintRole::ALL {
        let tile = find(&ui, &view, &format!("surface-{role:?}"));
        assert!(ui.bounds(&tile).unwrap().is_some(), "{role:?}");
    }
    let press_key = |ui: &mut Runtime, key: &str| {
        let button = find(ui, &view, key);
        click(ui, &button);
    };
    let theme = ui.theme();
    let mode = theme.mode().unwrap();
    // The sample button is an ordinary one, so it shows what the theme draws.
    let sample = find(&ui, &view, "sample-button");
    let sample = ui.inspection_id(&sample).unwrap();
    let background = |ui: &mut Runtime| {
        ui.paint().unwrap();
        ui.inspect()
            .components
            .into_iter()
            .find(|item| item.id == sample)
            .unwrap()
            .details
            .box_model
            .background
    };
    assert!(matches!(
        background(&mut ui),
        Some(PaintInspection::Solid { .. })
    ));
    press_key(&mut ui, "quick-soft");
    assert!(matches!(
        background(&mut ui),
        Some(PaintInspection::Linear { .. })
    ));
    press_key(&mut ui, "surface-ButtonFrame");
    press_key(&mut ui, "quick-flat");
    assert!(matches!(
        background(&mut ui),
        Some(PaintInspection::Solid { .. })
    ));
    let controls = find(&ui, &view, "family-ControlSurface");
    let choose = find(&ui, &controls, "choose-family");
    click(&mut ui, &choose);
    assert_eq!(text(&ui, "separate-count"), ["1 state keeps its own fill."]);
    press_key(&mut ui, "rejoin");
    assert!(matches!(
        background(&mut ui),
        Some(PaintInspection::Linear { .. })
    ));
    // The fill can be copied to another family, or to everything.
    press_key(&mut ui, "assign-titles");
    let group = |group| theme.group_paint_override(mode, group).unwrap();
    assert_eq!(
        group(PaintGroup::HeaderSurface),
        group(PaintGroup::ControlSurface)
    );
    assert_eq!(group(PaintGroup::PanelSurface), None);
    press_key(&mut ui, "assign-every-surface");
    for &role in PaintRole::ALL {
        let own = theme.paint_override(mode, role).unwrap();
        assert_eq!(own.is_none(), role.group().is_some(), "{role:?}");
    }
    assert!(group(PaintGroup::PanelSurface).is_some());
    press_key(&mut ui, "undo");
    assert_eq!(group(PaintGroup::PanelSurface), None);
    // The editor follows a mode switch made elsewhere.
    theme.set_mode(ThemeMode::Light).unwrap();
    settle(&mut ui);
    press_key(&mut ui, "quick-soft");
    assert!(
        theme
            .group_paint_override(ThemeMode::Light, PaintGroup::ControlSurface)
            .unwrap()
            .is_some()
    );
    assert!(ui.validation_report().issues.is_empty());
}

#[test]
fn measurements_edit_the_active_density_in_place_and_restore() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "theme-metrics");
    let view = page(&ui, &root, "theme-metrics");
    let theme = ui.theme();
    let density = theme.density().unwrap();
    let current = |role| theme.metrics(density).unwrap().metric(role);
    let before = current(MetricRole::CornerRadius);
    let edit = find(&ui, &view, "edit-CornerRadius");
    ui.focus(&edit).unwrap();
    press(&mut ui, KeyCode::ArrowUp);
    press(&mut ui, KeyCode::ArrowUp);
    assert_eq!(current(MetricRole::CornerRadius), before + 2.);
    // Steps on one control that follow closely are undone together.
    let undo = find(&ui, &view, "undo");
    click(&mut ui, &undo);
    assert_eq!(current(MetricRole::CornerRadius), before);
    let redo = find(&ui, &view, "redo");
    click(&mut ui, &redo);
    let restore = find(&ui, &view, "restore-CornerRadius");
    click(&mut ui, &restore);
    assert_eq!(current(MetricRole::CornerRadius), before);
    // A value the theme refuses keeps the previous one and says why.
    let size = find(&ui, &view, "edit-MicroSize");
    ui.focus(&size).unwrap();
    press(&mut ui, KeyCode::F2);
    ui.text_input("0").unwrap();
    press(&mut ui, KeyCode::Enter);
    assert_eq!(current(MetricRole::MicroSize), 10.);
    assert!(text(&ui, "status")[0].starts_with("Micro size:"));
}

#[test]
fn a_densitys_style_can_be_used_in_every_density_and_undone() {
    use pert_ui::{Density, ThemeMetrics};
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "theme-metrics");
    let view = page(&ui, &root, "theme-metrics");
    let theme = ui.theme();
    use MetricRole::*;
    let style = [
        (CornerRadius, 9),
        (BorderWidth, 3),
        (FocusWidth, 4),
        (BodySize, 15),
        (HeadingSize, 20),
        (MicroSize, 11),
        (CaptionSize, 13),
        (MonospaceSize, 16),
    ];
    let with = |metrics: ThemeMetrics, changes: &[(MetricRole, u16)]| {
        changes.iter().fold(metrics, |metrics, &(role, px)| {
            metrics.with_metric(role, px.into()).unwrap()
        })
    };
    let compact = ThemeMetrics::for_density(Density::Compact);
    let styled = with(with(compact, &style), &[(ItemGap, 9)]);
    theme.set_metrics(Density::Compact, styled).unwrap();
    theme.set_density(Density::Compact).unwrap();
    settle(&mut ui);
    let before = theme.theme().unwrap();
    let share = find(&ui, &view, "share-style");
    click(&mut ui, &share);
    for density in [Density::Standard, Density::Comfortable] {
        let metrics = theme.metrics(density).unwrap();
        let expected = with(ThemeMetrics::for_density(density), &style);
        assert_eq!(metrics, expected, "the gap keeps its own value");
    }
    assert_eq!(theme.metrics(Density::Compact).unwrap(), styled);
    let undo = find(&ui, &view, "undo");
    click(&mut ui, &undo);
    assert_eq!(theme.theme().unwrap(), before);
}

#[test]
fn the_palette_editor_edits_the_chosen_color_of_the_active_mode() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "theme-palette");
    let view = page(&ui, &root, "theme-palette");
    let theme = ui.theme();
    let color = |mode, role| theme.palette(mode).unwrap().color(role);
    let tile = find(&ui, &view, "Secondary");
    click(&mut ui, &tile);
    assert_eq!(text(&ui, "editing-color"), ["Secondary"]);
    let hue = find(&ui, &view, "hue");
    ui.focus(&hue).unwrap();
    press(&mut ui, KeyCode::ArrowRight);
    let built_in = Palette::dark().color(ColorRole::Secondary);
    assert_ne!(color(ThemeMode::Dark, ColorRole::Secondary), built_in);
    assert_eq!(
        theme.palette(ThemeMode::Light).unwrap(),
        Palette::light(),
        "the other mode is untouched"
    );
    let restore = find(&ui, &view, "restore-color");
    click(&mut ui, &restore);
    assert_eq!(theme.palette(ThemeMode::Dark).unwrap(), Palette::dark());
    // A mode switch elsewhere retargets the same role.
    theme.set_mode(ThemeMode::Light).unwrap();
    settle(&mut ui);
    let hue = find(&ui, &view, "hue");
    ui.focus(&hue).unwrap();
    press(&mut ui, KeyCode::ArrowRight);
    assert_ne!(
        color(ThemeMode::Light, ColorRole::Secondary),
        Palette::light().color(ColorRole::Secondary)
    );
    assert_eq!(color(ThemeMode::Dark, ColorRole::Secondary), built_in);
}

#[test]
fn a_palette_colors_picker_does_not_start_from_the_previous_color() {
    // Black has no hue or saturation of its own, so a picker that had shown
    // another color first would keep that one's.
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "theme-palette");
    let view = page(&ui, &root, "theme-palette");
    let theme = ui.theme();
    let blue = Color::from_hex("#0000ff").unwrap();
    for (role, color) in [
        (ColorRole::Primary, blue),
        (ColorRole::OnPrimary, Color::from_hex("#000000").unwrap()),
    ] {
        theme.set_color(ThemeMode::Dark, role, color).unwrap();
    }
    for key in ["Primary", "OnPrimary"] {
        let tile = find(&ui, &view, key);
        ui.reveal(&tile).unwrap();
        settle(&mut ui);
        click(&mut ui, &tile);
    }
    let area = find(&ui, &view, "area");
    ui.focus(&area).unwrap();
    press(&mut ui, KeyCode::ArrowUp);
    let [red, green, blue, _] = theme
        .palette(ThemeMode::Dark)
        .unwrap()
        .color(ColorRole::OnPrimary)
        .to_srgb8();
    assert!(
        red > 0 && red == green && green == blue,
        "{red} {green} {blue}"
    );
}

#[test]
fn text_typed_for_one_palette_color_does_not_stay_for_the_next() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "theme-palette");
    let view = page(&ui, &root, "theme-palette");
    let theme = ui.theme();
    let role = |role| theme.palette(ThemeMode::Dark).unwrap().color(role);
    // Two roles of one color, so that only the role changes.
    assert_eq!(role(ColorRole::OnPrimary), role(ColorRole::OnSecondary));
    let choose = |ui: &mut Runtime, key: &str| {
        let tile = find(ui, &view, key);
        ui.reveal(&tile).unwrap();
        settle(ui);
        click(ui, &tile);
    };
    let hex = |ui: &Runtime| find(ui, &find(ui, &view, "hex"), "input");
    choose(&mut ui, "OnPrimary");
    let field = hex(&ui);
    let shown = |ui: &Runtime, field| {
        let id = ui.inspection_id(field).unwrap();
        let result = ui.query(&InspectionQuery::components(Selector::id(id)).detail(Detail::Full));
        result.components[0].details.properties["text"].clone()
    };
    let saved = shown(&ui, &field);
    ui.reveal(&field).unwrap();
    ui.focus(&field).unwrap();
    ui.text_command(&field, TextCommand::SelectAll).unwrap();
    ui.text_input("#zz").unwrap();
    settle(&mut ui);
    assert_eq!(shown(&ui, &field), InspectValue::Text("#zz".into()));
    choose(&mut ui, "OnSecondary");
    assert_eq!(text(&ui, "editing-color"), ["Text on secondary"]);
    let field = hex(&ui);
    assert_eq!(shown(&ui, &field), saved);
}

/// The dark fill of the family the theme editor shows first.
fn family_fill(ui: &Runtime) -> Option<pert_ui::ThemePaint> {
    ui.theme()
        .group_paint_override(ThemeMode::Dark, pert_ui::PaintGroup::ControlSurface)
        .unwrap()
}
fn theme_editor() -> (Runtime, WidgetId) {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "theme-editor");
    tall(&mut ui);
    let view = page(&ui, &root, "theme-editor");
    (ui, view)
}
fn click_in(ui: &mut Runtime, view: &WidgetId, key: &str) {
    let id = find(ui, view, key);
    click(ui, &id);
}

#[test]
fn a_step_taken_back_leaves_the_step_before_it_whole() {
    let (mut ui, view) = theme_editor();
    click_in(&mut ui, &view, "quick-soft");
    let soft = family_fill(&ui);
    assert!(soft.is_some());
    let tone = find(&ui, &view, "tone");
    ui.focus(&tone).unwrap();
    press(&mut ui, KeyCode::ArrowRight);
    press(&mut ui, KeyCode::ArrowLeft);
    assert_eq!(family_fill(&ui), soft);
    press(&mut ui, KeyCode::ArrowRight);
    assert_ne!(family_fill(&ui), soft);
    click_in(&mut ui, &view, "undo");
    assert_eq!(family_fill(&ui), soft);
    click_in(&mut ui, &view, "undo");
    assert_eq!(family_fill(&ui), None);
}

#[test]
fn undo_keeps_other_colors_and_sizes_changed_past_the_editor() {
    use pert_ui::MetricRole;
    let (mut ui, root) = mounted();
    let theme = ui.theme();
    let outline = Color::from_srgb8(1, 2, 3, 255);
    let dark = |ui: &Runtime| ui.theme().palette(ThemeMode::Dark).unwrap();
    // A seeded base is taken back under a color that was set meanwhile.
    open(&mut ui, &root, "theme-presets");
    let presets = page(&ui, &root, "theme-presets");
    click_in(&mut ui, &presets, "seed-red");
    theme
        .set_color(ThemeMode::Dark, ColorRole::Outline, outline)
        .unwrap();
    settle(&mut ui);
    click_in(&mut ui, &presets, "undo");
    let kept = Palette::dark().with_color(ColorRole::Outline, outline);
    assert_eq!(dark(&ui), kept);
    click_in(&mut ui, &presets, "redo");
    assert_eq!(dark(&ui).color(ColorRole::Outline), outline);
    assert_ne!(dark(&ui), kept);
    click_in(&mut ui, &presets, "undo");
    // The same within steps of one control that merge.
    open(&mut ui, &root, "theme-editor");
    tall(&mut ui);
    let editor = page(&ui, &root, "theme-editor");
    click_in(&mut ui, &editor, "quick-soft");
    let tone = find(&ui, &editor, "tone");
    ui.focus(&tone).unwrap();
    press(&mut ui, KeyCode::ArrowRight);
    let muted = Color::from_srgb8(9, 9, 9, 255);
    theme
        .set_color(ThemeMode::Dark, ColorRole::Muted, muted)
        .unwrap();
    settle(&mut ui);
    press(&mut ui, KeyCode::ArrowRight);
    click_in(&mut ui, &editor, "undo");
    assert_eq!(dark(&ui).color(ColorRole::Muted), muted);
    // One measurement is taken back, another one set meanwhile stays.
    open(&mut ui, &root, "theme-metrics");
    let sizes = page(&ui, &root, "theme-metrics");
    let density = theme.density().unwrap();
    let metric = |role| theme.metrics(density).unwrap().metric(role);
    let before = metric(MetricRole::CornerRadius);
    let field = find(&ui, &sizes, "edit-CornerRadius");
    ui.focus(&field).unwrap();
    press(&mut ui, KeyCode::ArrowUp);
    assert_ne!(metric(MetricRole::CornerRadius), before);
    let wide = theme
        .metrics(density)
        .unwrap()
        .with_metric(MetricRole::FocusWidth, Length::from(7))
        .unwrap();
    theme.set_metrics(density, wide).unwrap();
    settle(&mut ui);
    click_in(&mut ui, &sizes, "undo");
    assert_eq!(metric(MetricRole::CornerRadius), before);
    assert_eq!(metric(MetricRole::FocusWidth), 7.0);
}

#[test]
fn a_refused_position_stays_with_its_color() {
    let (mut ui, view) = theme_editor();
    click_in(&mut ui, &view, "quick-soft");
    click_in(&mut ui, &view, "add-stop");
    let field = |ui: &Runtime| {
        let holder = find(ui, &view, "stop-position");
        ui.children(&holder).unwrap().remove(0)
    };
    let shown = |ui: &Runtime| {
        let id = ui.inspection_id(&field(ui)).unwrap();
        let item = ui.inspect().components.into_iter().find(|c| c.id == id);
        item.unwrap().details.properties
    };
    let type_position = |ui: &mut Runtime, text: &str| {
        ui.focus(&field(ui)).unwrap();
        press(ui, KeyCode::F2);
        ui.text_input(text).unwrap();
        press(ui, KeyCode::Enter);
    };
    // Two colors at one place, so that their positions are equal. The field
    // stays while its own color moves.
    let own = field(&ui);
    type_position(&mut ui, "0");
    assert_eq!(field(&ui), own);
    let stops = family_fill(&ui).unwrap().stops().to_vec();
    assert_eq!(stops[0].0, stops[1].0);
    let settled = shown(&ui);
    type_position(&mut ui, "101");
    assert_ne!(shown(&ui), settled, "the refused draft stays");
    let bar = find(&ui, &view, "color-bar");
    ui.focus(&bar).unwrap();
    settle(&mut ui);
    assert_ne!(shown(&ui), settled, "for correction");
    press(&mut ui, KeyCode::ArrowUp);
    assert_ne!(field(&ui), own);
    assert_eq!(shown(&ui), settled, "the other color starts without it");
    assert!(ui.validation_report().issues.is_empty());
}

#[test]
fn a_refused_number_does_not_stay_for_another_ramp() {
    let (mut ui, view) = theme_editor();
    let field = |ui: &Runtime, key: &str| {
        let holder = find(ui, &view, key);
        ui.children(&holder).unwrap().remove(0)
    };
    click_in(&mut ui, &view, "quick-soft");
    for replace in ["quick-raised", "undo", "redo"] {
        let before = ["stop-position", "tone-number"].map(|key| field(&ui, key));
        let position = &before[0];
        ui.focus(position).unwrap();
        press(&mut ui, KeyCode::F2);
        ui.text_input("101").unwrap();
        press(&mut ui, KeyCode::Enter);
        click_in(&mut ui, &view, replace);
        let after = ["stop-position", "tone-number"].map(|key| field(&ui, key));
        assert!(before.iter().zip(&after).all(|(a, b)| a != b), "{replace}");
    }
    assert!(ui.validation_report().issues.is_empty());
}

#[test]
fn each_drag_of_a_color_picker_is_a_step_of_its_own() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "theme-palette");
    tall(&mut ui);
    let view = page(&ui, &root, "theme-palette");
    let theme = ui.theme();
    let palette = || theme.palette(ThemeMode::Dark).unwrap();
    let hue = find(&ui, &find(&ui, &view, "edit-rgba"), "hue");
    ui.paint().unwrap();
    let size = ui.bounds(&hue).unwrap().unwrap();
    let path = |from: f32, to: f32| {
        let at = |x: f32| [size.width() * x, size.height() / 2.];
        [at(from), at(to)]
    };
    let start = palette();
    drag(&mut ui, &hue, &path(0.3, 0.4));
    let first = palette();
    assert_ne!(first, start);
    let later = ui.now() + std::time::Duration::from_millis(80);
    ui.flush(later).unwrap();
    drag(&mut ui, &hue, &path(0.4, 0.8));
    assert_ne!(palette(), first);
    click_in(&mut ui, &view, "undo");
    assert_eq!(palette(), first);
    click_in(&mut ui, &view, "undo");
    assert_eq!(palette(), start);
}

#[test]
fn a_drag_ends_where_the_pointer_was_released() {
    let (mut ui, view) = theme_editor();
    click_in(&mut ui, &view, "quick-soft");
    let soft = family_fill(&ui);
    // Presses, moves to one place and releases at another.
    let end_elsewhere = |ui: &mut Runtime, key: &str, at: [[f32; 2]; 3]| {
        let id = find(ui, &view, key);
        ui.paint().unwrap();
        let origin = ui.bounds(&id).unwrap().unwrap();
        for (at, kind) in [
            (at[0], PointerKind::Move),
            (at[0], PointerKind::Press(PointerButton::Primary)),
            (at[1], PointerKind::Move),
            (at[2], PointerKind::Release(PointerButton::Primary)),
        ] {
            let point = Point::new(origin.x() + at[0], origin.y() + at[1]).unwrap();
            Driver::new(ui).pointer(point, kind).unwrap();
            settle(ui);
        }
        let fill = family_fill(ui);
        click_in(ui, &view, "undo");
        assert_eq!(family_fill(ui), soft, "{key} is one step");
        fill.unwrap()
    };
    let width = |ui: &Runtime, key: &str| {
        let id = find(ui, &view, key);
        ui.bounds(&id).unwrap().unwrap().width()
    };
    for key in ["color-bar", "paint-canvas", "tone"] {
        let w = width(&ui, key);
        let height = {
            let id = find(&ui, &view, key);
            ui.bounds(&id).unwrap().unwrap().height()
        };
        // The bar's last color, the canvas's end handle, the slider's thumb.
        let start = match key {
            "color-bar" => [w - 12., 16.],
            "paint-canvas" => [14., height - 14.],
            _ => [w / 2., 16.],
        };
        let by = |dx: f32, dy: f32| [start[0] + dx, start[1] + dy];
        let (far, near) = match key {
            "paint-canvas" => (by(0., -60.), by(0., -20.)),
            _ => (by(-60., 0.), by(-20., 0.)),
        };
        let straight = end_elsewhere(&mut ui, key, [start, near, near]);
        let detour = end_elsewhere(&mut ui, key, [start, far, near]);
        assert_eq!(straight, detour, "{key}");
        let moved = end_elsewhere(&mut ui, key, [start, far, far]);
        assert_ne!(straight, moved, "{key}");
    }
}

#[test]
fn a_detour_over_solid_keeps_the_newer_color() {
    let (mut ui, view) = theme_editor();
    let kind = find(&ui, &view, "fill-kind");
    let choose = |ui: &mut Runtime, steps: usize| {
        ui.focus(&kind).unwrap();
        press(ui, KeyCode::Home);
        for _ in 0..steps {
            press(ui, KeyCode::ArrowRight);
        }
        settle(ui);
    };
    click_in(&mut ui, &view, "quick-gloss");
    let gloss = family_fill(&ui).unwrap();
    // A detour that changes nothing brings the ramp back.
    ui.focus(&kind).unwrap();
    press(&mut ui, KeyCode::ArrowLeft);
    press(&mut ui, KeyCode::ArrowRight);
    assert_eq!(family_fill(&ui), Some(gloss.clone()));
    press(&mut ui, KeyCode::ArrowLeft);
    let tone = find(&ui, &view, "tone");
    ui.focus(&tone).unwrap();
    press(&mut ui, KeyCode::ArrowRight);
    let solid = family_fill(&ui).unwrap();
    assert_eq!(solid.stops().len(), 1);
    ui.focus(&kind).unwrap();
    press(&mut ui, KeyCode::ArrowRight);
    let ramp = family_fill(&ui).unwrap();
    assert_ne!(ramp.stops(), gloss.stops());
    choose(&mut ui, 0);
    assert_eq!(family_fill(&ui), None);
}

#[test]
fn a_color_set_to_what_it_was_no_longer_claims_to_follow() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "theme-palette");
    tall(&mut ui);
    let theme = ui.theme();
    let view = page(&ui, &root, "theme-palette");
    let role = ColorRole::ButtonPressed;
    let same = Palette::dark().color(role);
    theme.set_color(ThemeMode::Dark, role, same).unwrap();
    settle(&mut ui);
    let field = ui.find_descendant(&view, "edit-rgba").unwrap();
    assert!(field.is_some());
    let state = |ui: &Runtime| text(ui, "color-state");
    let chooser = format!("choose-{role:?}");
    let chooser = ui
        .inspect()
        .components
        .into_iter()
        .find(|item| item.key == chooser || item.key == format!("{role:?}"));
    let Some(chooser) = chooser else {
        panic!("no row for {role:?}");
    };
    let id = ui.find_descendant(&view, &chooser.key).unwrap().unwrap();
    let outcome = ui.reveal(&id).unwrap();
    assert!(outcome.is_revealed(), "{outcome:?}");
    settle(&mut ui);
    click(&mut ui, &id);
    assert!(!state(&ui)[0].starts_with("Follows"), "{:?}", state(&ui));
    click_in(&mut ui, &view, "restore-color");
    assert!(state(&ui)[0].starts_with("Follows"), "{:?}", state(&ui));
}

#[test]
fn the_typeface_selectors_follow_a_font_chosen_on_another_page() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "theme-type");
    let shown = |ui: &Runtime| {
        let view = page(ui, &root, "theme-type");
        let mut ids = vec![find(ui, &view, "Body-font")];
        let mut next = 0;
        while let Some(id) = ids.get(next).cloned() {
            ids.extend(ui.children(&id).unwrap());
            next += 1;
        }
        let ids: Vec<_> = ids.iter().map(|id| ui.inspection_id(id).unwrap()).collect();
        let parts = ui.inspect().components.into_iter();
        let parts = parts.filter(|item| ids.contains(&item.id));
        format!(
            "{:?}",
            parts
                .map(|item| item.details.properties)
                .collect::<Vec<_>>()
        )
    };
    let default = shown(&ui);
    open(&mut ui, &root, "fonts");
    let fonts = page(&ui, &root, "fonts");
    click_in(&mut ui, &fonts, "alternate-font");
    open(&mut ui, &root, "theme-type");
    let other = shown(&ui);
    assert_ne!(other, default);
    assert!(other.contains("Another font"), "{other}");
    open(&mut ui, &root, "fonts");
    click_in(&mut ui, &fonts, "default-font");
    open(&mut ui, &root, "theme-type");
    assert_eq!(shown(&ui), default);
    assert!(ui.validation_report().issues.is_empty());
    assert!(ui.next_deadline().is_none());
}

#[test]
fn the_drawn_editors_leave_modified_keys_to_commands() {
    let (mut ui, view) = theme_editor();
    click_in(&mut ui, &view, "quick-soft");
    let soft = family_fill(&ui);
    for key in ["tone", "color-bar", "paint-canvas"] {
        let id = find(&ui, &view, key);
        ui.focus(&id).unwrap();
        settle(&mut ui);
        for modifier in [KeyCode::AltLeft, KeyCode::ControlLeft] {
            ui.key_input(modifier, KeyAction::Press).unwrap();
            press(&mut ui, KeyCode::ArrowRight);
            ui.key_input(modifier, KeyAction::Release).unwrap();
            assert_eq!(family_fill(&ui), soft, "{key} {modifier:?}");
        }
        // A key that was taken stays taken when a modifier joins.
        ui.key_input(KeyCode::ArrowRight, KeyAction::Press).unwrap();
        settle(&mut ui);
        let first = family_fill(&ui);
        ui.key_input(KeyCode::ControlLeft, KeyAction::Press)
            .unwrap();
        ui.key_input(KeyCode::ArrowRight, KeyAction::Repeat)
            .unwrap();
        settle(&mut ui);
        if key == "tone" {
            assert_ne!(family_fill(&ui), first, "{key}");
        }
        ui.key_input(KeyCode::ArrowRight, KeyAction::Release)
            .unwrap();
        ui.key_input(KeyCode::ControlLeft, KeyAction::Release)
            .unwrap();
        while family_fill(&ui) != soft {
            click_in(&mut ui, &view, "undo");
        }
    }
}

#[test]
fn glyph_browser_filters_and_previews_before_applying_a_glyph() {
    let (mut ui, root) = mounted();
    ui.set_viewport(pert_ui::Viewport::new(1280., 1050., 1.).unwrap())
        .unwrap();
    open(&mut ui, &root, "theme-type");
    let view = page(&ui, &root, "theme-type");
    let list = find(&ui, &view, "glyph-list");
    let browser = find(&ui, &view, "glyph-filter");
    let filter = find(&ui, &browser, "filter");
    let tile = find(&ui, &view, "choose-Close");
    let draft = find(&ui, &find(&ui, &view, "glyph-name"), "name");
    assert!(ui.children(&list).unwrap().len() < 30);
    click(&mut ui, &tile);
    let sample = |ui: &mut Runtime| {
        let bounds = ui.bounds(&tile).unwrap().unwrap();
        let center = bounds.center();
        let frame = pert_ui::cpu::CpuRenderer::new()
            .render(&ui.paint().unwrap())
            .unwrap();
        let mut pixels = Vec::new();
        for y in bounds.y() as usize + 8..bounds.y() as usize + 42 {
            let at = 4 * (y * frame.width() as usize + center.x() as usize - 16);
            pixels.extend_from_slice(&frame.pixels()[at..at + 128]);
        }
        pixels
    };
    let original = sample(&mut ui);
    Driver::new(&mut ui)
        .replace_text(&filter, "diamond")
        .unwrap();
    settle(&mut ui);
    let rows = ui.children(&list).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(ui.key(&rows[0]).unwrap(), "diamond");
    Driver::new(&mut ui).click(&rows[0]).unwrap();
    settle(&mut ui);
    assert!(sample(&mut ui) == original);
    click_in(&mut ui, &view, "apply-glyph");
    assert_eq!(text(&ui, "status"), ["Updated Close."]);
    assert!(sample(&mut ui) != original);
    click_in(&mut ui, &view, "reset-glyph");
    assert!(sample(&mut ui) == original);
    Driver::new(&mut ui)
        .replace_text(&filter, "no_such_glyph")
        .unwrap();
    settle(&mut ui);
    assert!(ui.children(&list).unwrap().is_empty());
    assert!(text(&ui, "glyph-count")[0].contains("No matches"));
    Driver::new(&mut ui)
        .replace_text(&draft, "no_such_glyph")
        .unwrap();
    settle(&mut ui);
    assert_eq!(
        text(&ui, "glyph-preview"),
        ["Enter one character from the registered font."]
    );
    click_in(&mut ui, &view, "apply-glyph");
    assert!(sample(&mut ui) == original);
}

#[test]
fn every_color_role_is_named_whole_in_a_small_window() {
    let (mut ui, root) = mounted();
    for (width, height) in [(900.0, 600.0), (600.0, 600.0), (400.0, 600.0)] {
        ui.set_viewport(pert_ui::Viewport::new(width, height, 1.0).unwrap())
            .unwrap();
        open(&mut ui, &root, "theme");
        let inspected = ui.inspect();
        let names: Vec<_> = inspected
            .components
            .iter()
            .filter(|item| item.key == "name" && item.visible)
            .collect();
        assert!(names.len() >= 13, "{width}: {}", names.len());
        for name in names {
            let property = |key: &str| name.details.properties.get(key);
            assert_ne!(
                property("text_overflows"),
                Some(&pert_ui::InspectValue::Bool(true)),
                "{width}: {:?}",
                property("text")
            );
        }
    }
}
