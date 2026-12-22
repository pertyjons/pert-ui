use super::*;
use pert_ui::testing::HostIntegration;

#[test]
fn a_hidden_restart_probe_reports_interruption_after_resume() {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(320.0, 240.0, 1.0).unwrap())
        .unwrap();
    let capture = Capture::default();
    let interrupted = Rc::new(Cell::new(false));
    ui.mount_tree(Element::new(
        "restart-check",
        Finish {
            capture: capture.clone(),
            report: Rc::new(RefCell::new(None)),
            painted: Rc::new(Cell::new(false)),
            beat: None,
            interrupted: interrupted.clone(),
            until: None,
            notifier: None,
        },
    ))
    .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    assert!(ui.next_deadline().is_some());
    ui.set_window_visible(false).unwrap();
    assert!(interrupted.get());
    assert!(ui.next_deadline().is_none());
    ui.set_window_visible(true).unwrap();
    ui.flush(Duration::ZERO).unwrap();
    assert!(capture.borrow().is_none());
}

fn mounted() -> Runtime {
    let mut ui = crate::noto_runtime();
    crate::gallery::Gallery::new()
        .unwrap()
        .mount(&mut ui)
        .unwrap();
    ui.set_viewport(Viewport::new(960.0, 640.0, 1.0).unwrap())
        .unwrap();
    ui.flush(ui.now()).unwrap();
    ui
}

/// The headless half of the native restart check: a changed arrangement
/// survives encoding and a restore into a fresh gallery, entry by entry
/// and setting by setting.
#[test]
fn a_changed_sample_restores_into_a_fresh_gallery() {
    let ui = mounted();
    let initial = ui.capture_workspace().unwrap();
    let sample = sample(&ui).unwrap();
    let changes = difference(&initial, &sample).expect("the sample changes the defaults");
    assert!(changes.contains("changed"), "{changes}");
    assert!(changes.contains("settings"), "{changes}");

    let mut fresh = mounted();
    let decoded = Workspace::decode(&sample.encode()).unwrap();
    let report = fresh.restore_workspace(&decoded).unwrap();
    assert!(report.is_complete(), "{report:?}");
    fresh.flush(fresh.now()).unwrap();
    let restored = fresh.capture_workspace().unwrap();
    assert_eq!(difference(&sample, &restored), None);
    assert_eq!(fresh.theme().mode().unwrap(), ThemeMode::Light);
    assert_eq!(fresh.theme().density().unwrap(), Density::Compact);
    assert_eq!(
        fresh.ui_settings().zoom().unwrap(),
        UiZoom::new(1.25).unwrap()
    );
}

#[test]
fn original_gallery_restores_into_the_new_catalogue() {
    let (document, migrated) = crate::workspace::decode(include_str!(
        "../../tests/fixtures/original-gallery.workspace"
    ))
    .unwrap();
    assert!(migrated);
    let mut ui = mounted();
    let report = ui.restore_workspace(&document).unwrap();
    assert!(report.is_complete(), "{report:?}");
    ui.flush(ui.now()).unwrap();
    let restored = ui.capture_workspace().unwrap();
    let actual: BTreeMap<_, _> = restored.entries().collect();
    for (path, state) in document.entries() {
        assert_eq!(actual.get(path), Some(&state), "{path}");
    }
    assert_eq!(restored.settings(), document.settings());
}

#[test]
fn visible_legacy_page_wins_when_categories_converge() {
    let text = include_str!("../../tests/fixtures/original-gallery.workspace").replace(
        "tabs selected=\"controls-category\"",
        "tabs selected=\"text-category\"",
    );
    let (document, _) = crate::workspace::decode(&text).unwrap();
    let selected = |suffix: &str| {
        document
            .entries()
            .find(|(path, _)| path.to_string().ends_with(suffix))
            .and_then(|(_, state)| state.get("selected")?.as_text())
    };
    assert_eq!(selected("/gallery-tabs"), Some("controls-forms"));
    assert_eq!(selected("/controls-forms/category-pages"), Some("editing"));
}

#[test]
fn legacy_migration_rejects_pages_outside_the_original_category() {
    let original = include_str!("../../tests/fixtures/original-gallery.workspace");
    for key in ["workspace", "file-dialog"] {
        let selection = original.replace(
            "tabs selected=\"forms\"",
            &format!("tabs selected=\"{key}\""),
        );
        let descendant = original.replace(
            "controls-category/category-pages/chips/viewport",
            &format!("controls-category/category-pages/{key}/viewport"),
        );
        for text in [selection, descendant] {
            assert!(crate::workspace::decode(&text).is_err(), "{key}");
        }
    }
}

#[test]
fn a_mismatch_names_missing_extra_and_changed_paths_and_settings() {
    let ui = mounted();
    let initial = ui.capture_workspace().unwrap();
    let entries: Vec<_> = initial
        .entries()
        .map(|(path, state)| (path.clone(), state.clone()))
        .collect();
    let (dropped, kept) = entries.split_first().unwrap();
    let without_first = Workspace::new(*initial.settings(), kept.to_vec()).unwrap();
    let missing = difference(&initial, &without_first).unwrap();
    assert!(missing.starts_with("missing") && missing.contains(&dropped.0.to_string()));
    let extra = difference(&without_first, &initial).unwrap();
    assert!(extra.starts_with("extra") && extra.contains(&dropped.0.to_string()));

    let (path, state) = entries
        .iter()
        .find(|(_, state)| state.kind() == "split")
        .unwrap();
    let moved = ViewState::new("split")
        .unwrap()
        .with("rule", WorkspaceValue::text("ratio").unwrap())
        .unwrap()
        .with("extent", WorkspaceValue::number(0.3).unwrap())
        .unwrap();
    assert_ne!(&moved, state);
    let changed = Workspace::new(
        *initial.settings(),
        entries.iter().map(|(other, value)| {
            (
                other.clone(),
                if other == path {
                    moved.clone()
                } else {
                    value.clone()
                },
            )
        }),
    )
    .unwrap();
    let report = difference(&initial, &changed).unwrap();
    assert!(report.starts_with("changed") && report.contains(&path.to_string()));

    let mut relit = initial.clone();
    relit
        .set_settings((*initial.settings()).with_theme_mode(Some(ThemeMode::Light)))
        .unwrap();
    let mut darkened = initial.clone();
    darkened
        .set_settings((*initial.settings()).with_theme_mode(Some(ThemeMode::Dark)))
        .unwrap();
    let settings = difference(&relit, &darkened).unwrap();
    assert!(settings.starts_with("settings"), "{settings}");
    assert_eq!(difference(&initial, &initial.clone()), None);
}
