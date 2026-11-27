//! Theme, workspace, profiler and debug overlay examples.
use super::support::*;
use pert_ui::prelude::*;
use pert_ui::testing::HostIntegration;
use pert_ui::{DebugOverlay, Palette, TextEditError, ThemeMode, ValidationCode, Workspace};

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
fn profiler_controls_capture_pause_clear_and_do_not_poll() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "profiling");
    let refresh = find(&ui, &root, "refresh-profile");
    click(&mut ui, &refresh);
    assert!(text(&ui, "profile-report")[0].contains("Recording: true"));
    assert!(text(&ui, "profile-report")[0].contains("Total ms"));
    let pause = find(&ui, &root, "disable-profile");
    click(&mut ui, &pause);
    let snapshot = ui.profile();
    assert!(!snapshot.enabled);
    let clear = find(&ui, &root, "clear-profile");
    click(&mut ui, &clear);
    assert!(ui.profile().stats.is_empty());
    let enable = find(&ui, &root, "enable-profile");
    click(&mut ui, &enable);
    assert!(ui.profile().enabled);
    assert!(ui.next_deadline().is_none());
    ui.paint().unwrap();
}

#[test]
fn gallery_theme_controls_switch_modes_and_preserve_overrides() {
    let (mut ui, root) = mounted();
    // Start focused: choosing a setting returns focus to where it was, and with
    // nothing focused the titles would keep it.
    ui.focus(&find(&ui, &root, "gallery-tabs")).unwrap();
    settle(&mut ui);
    ui.paint().unwrap();
    choose_setting(&mut ui, 0, 1);
    assert_eq!(ui.theme().mode().unwrap(), ThemeMode::Light);
    open(&mut ui, &root, "theme");
    ui.paint().unwrap();
    let apply = find(&ui, &root, "override-primary");
    click(&mut ui, &apply);
    let palette = ui.theme().palette(ThemeMode::Light).unwrap();
    assert_eq!(
        palette.color(ColorRole::Primary),
        palette.color(ColorRole::Secondary)
    );
    choose_setting(&mut ui, 0, 0);
    assert_eq!(
        ui.theme().palette(ThemeMode::Dark).unwrap(),
        Palette::dark()
    );
    choose_setting(&mut ui, 0, 1);
    assert_eq!(ui.theme().palette(ThemeMode::Light).unwrap(), palette);
    let reset = find(&ui, &root, "reset-palette");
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
    open(&mut ui, &root, "theme");
    ui.paint().unwrap();
    let red = find(&ui, &root, "seed-red");
    click(&mut ui, &red);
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
    open(&mut ui, &root, "theme");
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
    let apply = find(&ui, &root, "apply-seeds");
    click(&mut ui, &apply);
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
    click(&mut ui, &apply);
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
fn the_workspace_page_keeps_an_oversized_document_out_of_its_editor() {
    let (mut ui, root) = mounted();
    // The gallery is far larger than a bound text field may hold, which is the
    // case the page has to survive: writing the document into the editor would
    // fail the component's update and end the flush.
    assert!(
        ui.capture_workspace().unwrap().encode().len() > TextEditError::MAX_TEXT_BYTES,
        "this test only means something while the gallery's document is oversized",
    );
    open(&mut ui, &root, "workspace");
    let capture = find(&ui, &root, "capture");
    click(&mut ui, &capture);
    settle(&mut ui);
    assert_eq!(
        text(&ui, "document"),
        [String::new()],
        "the editor stays empty; the document is kept aside",
    );
    let status = text(&ui, "workspace-status").join(" ");
    assert!(status.contains("kept aside"), "{status}");
    // Restoring uses the document that was kept aside, not the empty editor.
    let restore = find(&ui, &root, "restore");
    click(&mut ui, &restore);
    settle(&mut ui);
    let status = text(&ui, "workspace-status").join(" ");
    assert!(
        status.starts_with("Applied ") && status.contains("rejected 0"),
        "{status}",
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
