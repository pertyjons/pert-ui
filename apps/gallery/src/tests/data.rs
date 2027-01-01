//! Collection, file, drag and drop, image and vector drawing examples.
use super::support::*;
use pert_ui::inspection::*;
use pert_ui::prelude::*;
use pert_ui::testing::HostIntegration;
use pert_ui::testing::*;
use pert_ui::{Capacity, Density, DrawCommand};
use std::time::Duration;

#[test]
fn static_live_wheel_scrolling_reuses_prepared_controls() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "live");
    // Focus would leave the page list, which a narrow window hides.
    ui.clear_focus();
    let scroll = find(&ui, &root, "static-scroll");
    let trace = find(&ui, &root, "live-trace");
    let first = find(&ui, &root, "static-0000");
    for (width, scale) in [(960.0, 1.0), (320.0, 1.25)] {
        ui.set_viewport(Viewport::new(width, 640.0, scale).unwrap())
            .unwrap();
        ui.flush(ui.now()).unwrap();
        ui.paint().unwrap();
        let scroll_bounds = ui.bounds(&scroll).unwrap();
        let shown = scroll_bounds.unwrap();
        let [_, y, _, h] = shown.values();
        assert!(h > 0.0 && y >= 0.0 && y + h <= 640.0);
        let position = shown.center();
        let trace_bounds = ui.bounds(&trace).unwrap();
        let before_y = ui.bounds(&first).unwrap().unwrap().y();
        ui.clear_profile().unwrap();
        for _ in 0..10 {
            assert_eq!(
                ui.pointer_input(PointerEvent::new(
                    position,
                    PointerKind::Scroll(Point::new(0.0, 40.25).unwrap()),
                ))
                .unwrap(),
                InputOutcome::Handled
            );
            ui.flush(ui.now()).unwrap();
            ui.paint().unwrap();
            assert_eq!(ui.bounds(&trace).unwrap(), trace_bounds);
            assert_eq!(ui.bounds(&scroll).unwrap(), scroll_bounds);
        }
        assert_eq!(ui.bounds(&first).unwrap().unwrap().y(), before_y - 402.5);
        // Scrolling may measure ancestor chrome and repaint changed hover states,
        // but retained controls must not measure or arrange newly revealed rows.
        for row in &ui.profile().stats {
            assert!(
                !matches!(
                    row.operation,
                    ProfileOperation::Measure | ProfileOperation::Arrange
                ) || !row.key.strip_prefix("static-").is_some_and(|suffix| {
                    suffix.len() == 4 && suffix.bytes().all(|byte| byte.is_ascii_digit())
                }),
                "unexpected control work: {row:?}"
            );
        }
        assert!(ui.validation_report().issues.is_empty());
        assert!(ui.next_deadline().is_none());
        assert!(!ui.needs_paint());
    }
}

#[test]
fn static_live_gallery_tab_retains_controls_and_suspends_presentation() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "live");
    let control = find(&ui, &root, "static-0000");
    ui.focus(&control).unwrap();
    press(&mut ui, KeyCode::Space);
    let run = find(&ui, &root, "run-live");
    ui.focus(&run).unwrap();
    press(&mut ui, KeyCode::Space);
    ui.paint().unwrap();
    assert!(ui.next_deadline().is_some());
    open(&mut ui, &root, "layout");
    ui.paint().unwrap();
    assert_eq!(ui.next_deadline(), None);
    assert_eq!(
        ui.flush(Duration::from_secs(30))
            .unwrap()
            .components_updated,
        0
    );
    assert!(!ui.needs_paint());
    open(&mut ui, &root, "live");
    assert_eq!(find(&ui, &root, "static-0000"), control);
    assert_eq!(
        ui.inspect()
            .components
            .iter()
            .find(|item| item.key == "static-0000")
            .unwrap()
            .details
            .properties["checked"],
        InspectValue::Bool(true)
    );
    assert!(ui.next_deadline().is_some());
    ui.paint().unwrap();
    assert!(ui.validation_report().issues.is_empty());
}

#[test]
fn virtual_list_tab_mounts_a_bounded_slice_and_reveals_by_key() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "virtual");
    let catalog = find(&ui, &root, "catalog");
    let mounted = ui.children(&catalog).unwrap().len();
    assert_eq!(
        text(&ui, "mounted-rows"),
        [format!("Mounted {mounted} of 100,000 rows")]
    );
    assert!(mounted > 0 && mounted < 40, "{mounted} rows mounted");
    let entry = ui
        .inspect()
        .components
        .into_iter()
        .find(|item| item.key == "catalog")
        .unwrap();
    assert_eq!(
        entry.details.properties["rows"],
        InspectValue::Number(100_000.0)
    );
    let first = find(&ui, &catalog, "entry-0");
    let pick = find(&ui, &first, "pick");
    click(&mut ui, &pick);
    assert_eq!(text(&ui, "picked"), ["Picked entry 1"]);
    // The focused row stays mounted outside the scrolling range.
    let center = ui.bounds(&catalog).unwrap().unwrap().center();
    ui.pointer_input(PointerEvent::new(
        center,
        PointerKind::Scroll(Point::new(0., 1200.).unwrap()),
    ))
    .unwrap();
    settle(&mut ui);
    assert_eq!(ui.focused(), Some(pick));
    let scrolled = ui.children(&catalog).unwrap();
    assert!(scrolled.contains(&first));
    assert!(ui.find_descendant(&catalog, "entry-1").unwrap().is_none());
    assert!(scrolled.len() > mounted);
    assert_eq!(
        text(&ui, "mounted-rows"),
        [format!("Mounted {} of 100,000 rows", scrolled.len())]
    );
    let jump = find(&ui, &root, "jump-last");
    click(&mut ui, &jump);
    let last = find(&ui, &root, "entry-99999");
    let [_, y, _, h] = ui.bounds(&last).unwrap().unwrap().values();
    let [_, top, _, height] = ui.bounds(&catalog).unwrap().unwrap().values();
    assert!(
        y >= top && y + h <= top + height,
        "revealed row is inside the list"
    );
    assert!(ui.children(&catalog).unwrap().len() < 40);
    assert_eq!(text(&ui, "jump-status"), ["Row reveal: found and mounted"]);
    // A key no row has completes the receipt as not found instead of
    // leaving the jump silently unanswered.
    let missing = find(&ui, &root, "jump-missing");
    click(&mut ui, &missing);
    assert_eq!(
        text(&ui, "jump-status"),
        ["Row reveal: no row has that key"]
    );
    assert_eq!(ui.next_deadline(), None);
}

#[test]
fn small_collection_views_share_identity_across_sorting() {
    let (mut ui, root) = mounted();
    ui.set_viewport(Viewport::new(960., 1200., 1.).unwrap())
        .unwrap();
    open(&mut ui, &root, "collections");
    assert_eq!(text(&ui, "simple-choice"), ["Active item: karate"]);
    let list = find(&ui, &root, "short-list");
    let table = find(&ui, &root, "short-table");
    let keys = |ui: &mut Runtime, view: &WidgetId| {
        Driver::new(ui)
            .address_children(view)
            .unwrap()
            .into_iter()
            .map(|row| row.segment)
            .collect::<Vec<_>>()
    };
    ui.focus(&list).unwrap();
    Driver::new(&mut ui).key(KeyCode::ArrowDown).unwrap();
    let first_row = ui.children(&list).unwrap()[0].clone();
    Driver::new(&mut ui).click(&first_row).unwrap();
    Driver::new(&mut ui).click(&first_row).unwrap();
    assert_eq!(
        text(&ui, "simple-presses"),
        ["Row presses 2 · Last key turrican-ii"]
    );
    assert!(text(&ui, "simple-choice").contains(&"Active item: turrican-ii".into()));
    Driver::new(&mut ui).click_item(&table, 0).unwrap();
    assert_eq!(
        keys(&mut ui, &table),
        ["karate", "beast", "last-ninja", "turrican-ii"]
    );
    assert_eq!(
        keys(&mut ui, &list),
        ["turrican-ii", "karate", "last-ninja", "beast"]
    );
    assert!(text(&ui, "simple-choice").contains(&"Active item: turrican-ii".into()));
    Driver::new(&mut ui).click_item(&table, 0).unwrap();
    assert_eq!(
        keys(&mut ui, &table),
        ["turrican-ii", "last-ninja", "beast", "karate"]
    );
    let body = ui.children(&table).unwrap()[0].clone();
    ui.focus(&body).unwrap();
    Driver::new(&mut ui).key(KeyCode::ArrowDown).unwrap();
    assert!(text(&ui, "simple-choice").contains(&"Active item: last-ninja".into()));
    Driver::new(&mut ui).click_item(&table, 1).unwrap();
    assert_eq!(
        keys(&mut ui, &table),
        ["last-ninja", "turrican-ii", "beast", "karate"]
    );
    assert!(text(&ui, "simple-choice").contains(&"Active item: last-ninja".into()));
}

#[test]
fn the_collections_page_navigates_a_grid_a_lazy_tree_and_a_sorted_table() {
    let (mut ui, root) = mounted();
    // Tall enough to show all three collections; one below the fold is clipped
    // away and cannot take focus.
    ui.set_viewport(Viewport::new(960.0, 2000.0, 1.0).unwrap())
        .unwrap();
    open(&mut ui, &root, "collections");
    let key = |ui: &mut Runtime, code: KeyCode| {
        ui.key_input(code, KeyAction::Press).unwrap();
        ui.key_input(code, KeyAction::Release).unwrap();
        ui.flush(Duration::ZERO).unwrap();
    };
    // Every collection mounts a bounded number of rows, whatever its size.
    for (collection, limit) in [("collections-grid", 80), ("collections-tree", 40)] {
        let id = find(&ui, &root, collection);
        assert!(ui.children(&id).unwrap().len() < limit, "{collection}");
    }
    let grid = find(&ui, &root, "collections-grid");
    ui.focus(&grid).unwrap();
    key(&mut ui, KeyCode::ArrowDown);
    key(&mut ui, KeyCode::ArrowDown);
    key(&mut ui, KeyCode::ArrowRight);
    assert!(text(&ui, "grid-active").contains(&"Active item: swatch-6".into()));

    // Expanding a folder asks for its twenty children and nothing deeper.
    let tree = find(&ui, &root, "collections-tree");
    ui.focus(&tree).unwrap();
    key(&mut ui, KeyCode::ArrowDown);
    key(&mut ui, KeyCode::ArrowRight);
    key(&mut ui, KeyCode::ArrowRight);
    assert!(text(&ui, "tree-active").contains(&"Active item: folder-1/folder-1".into()));

    let table = find(&ui, &root, "collections-table");
    let body = ui.children(&table).unwrap()[0].clone();
    assert!(ui.children(&body).unwrap().len() < 40);
    ui.focus(&body).unwrap();
    key(&mut ui, KeyCode::End);
    assert!(text(&ui, "table-active").contains(&"Active item: sample-100000".into()));
    // Walk to Note while keeping the sample identifier in view.
    let row = find(&ui, &body, "sample-100000");
    let cell = |ui: &Runtime, key: &str| ui.bounds(&find(ui, &row, key)).unwrap().unwrap();
    let sample = cell(&ui, "sample");
    let note = cell(&ui, "note");
    key(&mut ui, KeyCode::ArrowRight);
    assert!(text(&ui, "table-range").contains(&"Cell range: 1 × 1".into()));
    key(&mut ui, KeyCode::Escape);
    assert!(text(&ui, "table-range").contains(&"No cell range".into()));
    ui.key_input(KeyCode::ShiftLeft, KeyAction::Press).unwrap();
    for _ in 0..5 {
        key(&mut ui, KeyCode::ArrowRight);
    }
    ui.key_input(KeyCode::ShiftLeft, KeyAction::Release)
        .unwrap();
    assert!(text(&ui, "table-range").contains(&"Cell range: 1 × 6".into()));
    let visible = cell(&ui, "note");
    assert_eq!(cell(&ui, "sample"), sample);
    assert!(visible.x() < note.x());
    assert!(visible.x() >= sample.x() + sample.width());
    let bounds = ui.bounds(&table).unwrap().unwrap();
    assert!(visible.x() + visible.width() <= bounds.x() + bounds.width());
    key(&mut ui, KeyCode::Enter);
    assert!(text(&ui, "table-range").contains(&"No cell range".into()));
    ui.text_input("Calibrated").unwrap();
    key(&mut ui, KeyCode::Enter);
    let row = find(&ui, &body, "sample-100000");
    let label = find(&ui, &find(&ui, &row, "note"), "text");
    let id = ui.inspection_id(&label).unwrap();
    let shown = ui
        .inspect()
        .components
        .iter()
        .find(|component| component.id == id)
        .and_then(|component| component.details.properties.get("text").cloned());
    assert_eq!(shown, Some(InspectValue::Text("Calibrated".into())));
    assert_eq!(
        ui.focused(),
        Some(body.clone()),
        "Enter returns to the table"
    );
    // Enter on a column that is not edited in place reports the cell.
    key(&mut ui, KeyCode::ArrowLeft);
    key(&mut ui, KeyCode::Enter);
    assert!(text(&ui, "table-cell").contains(&"Activated sample-100000, column parity.".into()));

    // Rows of their own height stack without gaps and stay bounded.
    let notes = find(&ui, &root, "collections-notes");
    let rows = ui.children(&notes).unwrap();
    assert!(rows.len() < 40, "{} notes mounted", rows.len());
    let bounds: Vec<Rect> = rows
        .iter()
        .map(|row| ui.bounds(row).unwrap().unwrap())
        .collect();
    assert!(
        bounds
            .windows(2)
            .any(|pair| pair[0].height() != pair[1].height())
    );
    for pair in bounds.windows(2) {
        assert!((pair[0].y() + pair[0].height() - pair[1].y()).abs() < 0.01);
    }
    assert!(ui.validation_report().issues.is_empty());
    assert!(ui.next_deadline().is_none());
}

#[test]
fn the_collections_table_holds_the_note_editor_after_a_density_switch() {
    let (mut ui, root) = mounted();
    ui.set_viewport(Viewport::new(960.0, 2000.0, 1.0).unwrap())
        .unwrap();
    assert_eq!(ui.theme().density().unwrap(), Density::Standard);
    open(&mut ui, &root, "collections");
    // The page is mounted at Standard and switched to Comfortable, whose
    // ControlHeight is the tallest the gallery offers.
    ui.theme().set_density(Density::Comfortable).unwrap();
    settle(&mut ui);
    let table = find(&ui, &root, "collections-table");
    let body = ui.children(&table).unwrap()[0].clone();
    ui.focus(&body).unwrap();
    for code in [KeyCode::End]
        .into_iter()
        .chain(std::iter::repeat_n(KeyCode::ArrowRight, 6))
        .chain([KeyCode::Enter])
    {
        press(&mut ui, code);
    }
    let row = find(&ui, &body, "sample-100000");
    let editor = find(&ui, &find(&ui, &row, "note"), "note-editor");
    let comfortable = ui
        .theme()
        .metrics(Density::Comfortable)
        .unwrap()
        .metric(MetricRole::ControlHeight);
    assert_eq!(ui.bounds(&editor).unwrap().unwrap().height(), comfortable);
    let issues = ui.validation_report().issues;
    assert!(
        !issues
            .iter()
            .any(|issue| issue.code == ValidationCode::ExceedsFixedHeight),
        "{issues:?}"
    );
}

#[test]
fn the_collections_table_fits_a_bar_beside_its_percentage_in_the_progress_column() {
    let (mut ui, root) = mounted();
    ui.set_viewport(Viewport::new(960.0, 2000.0, 1.0).unwrap())
        .unwrap();
    open(&mut ui, &root, "collections");
    let table = find(&ui, &root, "collections-table");
    let body = ui.children(&table).unwrap()[0].clone();
    let row = find(&ui, &body, "sample-1");
    let progress = find(&ui, &row, "progress");
    let bounds = |key: &str| ui.bounds(&find(&ui, &progress, key)).unwrap().unwrap();
    let (cell, bar, percent) = (bounds("cell"), bounds("bar"), bounds("percent"));
    // The 160 px column's content is narrower than the bar's preferred 192
    // pixels, so the bar gives up width and the percentage stays inside.
    assert!(bar.width() < 192.0, "{bar:?}");
    assert!(
        percent.x() + percent.width() <= cell.x() + cell.width(),
        "{percent:?} in {cell:?}"
    );
    assert!(ui.validation_report().issues.is_empty());
}

#[test]
fn the_images_page_shares_one_upload_per_image() {
    let (mut ui, root) = mounted();
    ui.set_viewport(Viewport::new(1208.0, 1800.0, 1.0).unwrap())
        .unwrap();
    open(&mut ui, &root, "images");
    let scene = ui.paint().unwrap();
    // One test card drawn three times, one checker drawn twice and the
    // rasterized SVG dial once, plus the pert-ui mark in the menu bar: four
    // entries in the scene, seven commands. The page's monochrome marks are
    // coverage masks instead, so they add none.
    assert_eq!(scene.images().len(), 4);
    let draws = scene
        .commands()
        .iter()
        .filter(|command| matches!(command, DrawCommand::DrawImage { .. }))
        .count();
    assert_eq!(draws, 7);
    assert!(text(&ui, "formats").iter().any(|line| line.contains("Png")));
    let contain = ui
        .inspect()
        .components
        .into_iter()
        .find(|component| {
            component
                .details
                .semantics
                .as_ref()
                .is_some_and(|s| s.role == SemanticRole::Image && s.name.is_some())
                // A `Trace` is a named image too; a raster image reports pixels.
                && component.details.properties.contains_key("pixels")
        })
        .unwrap();
    assert_eq!(
        contain.details.properties.get("pixels"),
        Some(&InspectValue::Text("64x64".into()))
    );
    assert!(ui.validation_report().issues.is_empty());
    assert!(ui.next_deadline().is_none(), "images schedule nothing");
}

#[test]
fn the_images_page_refits_the_same_card_when_the_frame_changes() {
    let (mut ui, root) = mounted();
    ui.set_viewport(Viewport::new(1280., 1050., 1.).unwrap())
        .unwrap();
    open(&mut ui, &root, "images");
    let fits = find(&ui, &root, "fits");
    let selector = find(&ui, &root, "frame-shape");
    ui.focus(&selector).unwrap();
    settle(&mut ui);
    for (width, height) in [(200., 120.), (160., 160.), (120., 200.)] {
        let scene = ui.paint().unwrap();
        let mut source = None;
        for key in ["contain", "cover", "fill"] {
            let frame = find(&ui, &fits, key);
            let image = find(&ui, &frame, "image");
            let bounds = ui.bounds(&image).unwrap().unwrap();
            assert_eq!((bounds.width(), bounds.height()), (width, height));
            let (id, rect, clip) = scene
                .commands()
                .iter()
                .find_map(|command| match command {
                    DrawCommand::DrawImage {
                        rect, image, clip, ..
                    } if rect.center() == bounds.center() => Some((image, rect, clip)),
                    _ => None,
                })
                .unwrap();
            assert_eq!(*source.get_or_insert(id), id);
            let size = match key {
                "contain" => [width.min(height); 2],
                "cover" => {
                    assert_eq!(*clip, Some(bounds));
                    [width.max(height); 2]
                }
                _ => [width, height],
            };
            assert_eq!([rect.width(), rect.height()], size);
        }
        press(&mut ui, KeyCode::ArrowRight);
    }
}

#[test]
fn the_images_page_tints_its_svg_marks_and_keeps_the_dial_in_color() {
    let (mut ui, root) = mounted();
    ui.set_viewport(Viewport::new(1208.0, 1800.0, 1.0).unwrap())
        .unwrap();
    open(&mut ui, &root, "images");
    let dial = find(&ui, &root, "dial");
    let bounds = ui.bounds(&dial).unwrap().unwrap();
    assert_eq!((bounds.width(), bounds.height()), (144., 144.));
    let scene = ui.paint().unwrap();
    let theme = ui.theme();
    let palette = theme.palette(theme.mode().unwrap()).unwrap();
    // Each mark is coverage the theme colors, so three marks in three roles are
    // three tints over three masks and no image at all.
    for role in [ColorRole::OnSurface, ColorRole::Primary, ColorRole::Success] {
        let color = palette.color(role);
        assert!(
            scene.commands().iter().any(|command| matches!(
                command,
                DrawCommand::DrawMask { paint: pert_ui::Paint::Solid(tint), .. } if *tint == color
            )),
            "no mark drawn in {role:?}",
        );
    }
    // The same mark at three sizes is three rasterizations, one per size.
    let marks = ["mark-small", "mark-medium", "mark-large"];
    let widths: Vec<_> = marks
        .iter()
        .map(|key| {
            ui.inspect()
                .components
                .into_iter()
                .find(|component| component.key == *key)
                .and_then(|component| component.details.properties.get("pixel_width").cloned())
        })
        .collect();
    assert_eq!(
        widths,
        [16.0, 24.0, 48.0]
            .map(|width| Some(InspectValue::Number(width)))
            .to_vec(),
    );
    assert!(ui.next_deadline().is_none(), "drawings schedule nothing");
}

#[test]
fn the_images_page_decodes_with_background_work_and_delivers_on_the_ui_thread() {
    let (mut ui, root) = mounted();
    ui.set_viewport(Viewport::new(960.0, 1600.0, 1.0).unwrap())
        .unwrap();
    open(&mut ui, &root, "images");
    assert_eq!(text(&ui, "worker-status"), ["Not decoded yet."]);
    let button = find(&ui, &root, "decode-on-worker");
    // Two requests: whichever finishes first, only the second is shown.
    click(&mut ui, &button);
    click(&mut ui, &button);
    // The work delivers when it finishes; its result marks the runtime due.
    // Wait for both results: request 1 can arrive after request 2 is shown.
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while text(&ui, "worker-status") != ["Decoded on a worker thread (request 2)."]
        || text(&ui, "worker-received") != ["Results received: 2"]
    {
        assert_ne!(
            text(&ui, "worker-status"),
            ["Decoded on a worker thread (request 1)."],
            "an overtaken result is dropped"
        );
        assert!(
            std::time::Instant::now() < deadline,
            "the workers never delivered both results"
        );
        std::thread::sleep(Duration::from_millis(5));
        settle(&mut ui);
    }
    let scene = ui.paint().unwrap();
    // The worker's decoded badge is a fifth image beside the test card, the
    // checker, the dial and the menu bar's mark, drawn once more.
    assert_eq!(scene.images().len(), 5);
    let draws = scene
        .commands()
        .iter()
        .filter(|command| matches!(command, DrawCommand::DrawImage { .. }))
        .count();
    assert_eq!(draws, 8);
    // A sender queues its result before it wakes the runtime, so a flush can
    // deliver the result first and leave the runtime due once more. Each of the
    // two requests wakes it at most once; anything beyond that is not idle.
    let mut late_wakes = 0;
    while ui.next_deadline().is_some() {
        late_wakes += 1;
        assert!(late_wakes <= 2, "the page schedules work while idle");
        settle(&mut ui);
    }
}

#[test]
fn the_vector_shapes_page_preserves_geometry_and_supports_mask_fallback() {
    let (mut ui, root) = mounted();
    ui.set_viewport(Viewport::new(1208.0, 1800.0, 1.0).unwrap())
        .unwrap();
    open(&mut ui, &root, "shapes");
    let bounds = ui
        .inspect()
        .components
        .into_iter()
        .find(|component| component.key == "vector-shapes" && component.visible)
        .and_then(|component| component.details.box_model.border_box)
        .unwrap();
    assert_eq!([bounds[2], bounds[3]], [700.0, 196.0]);
    let scene = ui.paint().unwrap();
    assert!(scene.vectors().len() >= 15);
    let scene = scene.rasterized().unwrap();
    // Two stars, six cap strokes, three joins, two ellipses, a rounded
    // rectangle and a trace: every one a mask inside the component.
    let inside = scene
        .commands()
        .iter()
        .filter(|command| match command {
            DrawCommand::DrawMask { rect, .. } => {
                rect.x() >= bounds[0] - 8.0
                    && rect.y() >= bounds[1] - 8.0
                    && rect.x() + rect.width() <= bounds[0] + bounds[2] + 8.0
                    && rect.y() + rect.height() <= bounds[1] + bounds[3] + 8.0
            }
            _ => false,
        })
        .count();
    assert!(inside >= 15, "{inside} masks");
    assert!(ui.validation_report().issues.is_empty());
    assert!(ui.next_deadline().is_none(), "shapes schedule nothing");
}

#[test]
fn gallery_plots_link_navigation_and_keep_the_frequency_axis_independent()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "meters");
    ui.clear_focus();
    ui.set_viewport(Viewport::new(800., 800., 1.25)?)?;
    settle(&mut ui);
    let meters = page(&ui, &root, "meters");
    let chart = find(&ui, &meters, "comparison");
    let north = find(&ui, &meters, "north");
    let south = find(&ui, &meters, "south");
    let frequency = find(&ui, &meters, "frequency");
    assert!(ui.reveal(&chart)?.is_revealed());
    let read = |ui: &Runtime, id: &WidgetId, name: &str| {
        let key = ui.inspection_id(id).unwrap();
        ui.inspect()
            .components
            .iter()
            .find(|c| c.id == key)
            .unwrap()
            .details
            .properties
            .get(name)
            .cloned()
    };
    Driver::new(&mut ui).settle()?;
    let at = ui.bounds(&chart)?.ok_or("missing chart")?.center();
    let original = read(&ui, &chart, "x");
    let hz = read(&ui, &frequency, "x");
    assert!(hz.is_some() && original.is_some() && hz != original);
    Driver::new(&mut ui).click_at(at)?;
    for panel in [&chart, &north, &south] {
        assert_eq!(read(&ui, panel, "cursor"), Some(InspectValue::Number(4.)));
    }
    assert_eq!(read(&ui, &frequency, "cursor"), None);
    let mut driver = Driver::new(&mut ui);
    driver.pointer(at, PointerKind::Pinch(pert_ui::Magnification::new(2.)?))?;
    let zoom = read(&ui, &chart, "x");
    let bounds = |view: &Option<InspectValue>| {
        let Some(InspectValue::List(parts)) = view else {
            panic!("missing plot axis")
        };
        let [InspectValue::Number(lo), InspectValue::Number(hi), ..] = parts.as_slice() else {
            panic!("missing plot limits")
        };
        (*lo, *hi)
    };
    assert_eq!(bounds(&zoom), (2., 6.));
    for panel in [&north, &south] {
        assert_eq!(read(&ui, panel, "x"), zoom);
    }
    Driver::new(&mut ui).pointer(at, PointerKind::Scroll(Point::new(20., 0.)?))?;
    let moved = read(&ui, &chart, "x");
    let (lo, hi) = bounds(&moved);
    assert!(lo > 2. && hi > 6. && (hi - lo - 4.).abs() < 1e-8);
    for panel in [&north, &south] {
        assert_eq!(read(&ui, panel, "x"), moved);
    }
    assert_eq!(read(&ui, &frequency, "x"), hz);
    open(&mut ui, &root, "layout");
    open(&mut ui, &root, "meters");
    assert!(ui.reveal(&chart)?.is_revealed());
    ui.focus(&chart)?;
    settle(&mut ui);
    assert_eq!(read(&ui, &chart, "x"), moved);
    press(&mut ui, KeyCode::Home);
    for panel in [&chart, &north, &south] {
        assert_eq!(read(&ui, panel, "x"), original);
    }
    assert_eq!(read(&ui, &south, "cursor"), Some(InspectValue::Number(4.)));
    press(&mut ui, KeyCode::Escape);
    for panel in [&chart, &north, &south] {
        assert_eq!(read(&ui, panel, "cursor"), None);
    }
    ui.paint()?;
    assert!(!ui.needs_paint());
    assert!(ui.next_deadline().is_none());
    Ok(())
}

#[test]
fn the_level_and_trace_page_reads_its_sources_only_while_running() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "meters");
    assert!(
        ui.next_deadline().is_none(),
        "stopped widgets drain nothing"
    );
    let run = find(&ui, &root, "widgets-run");
    ui.focus(&run).unwrap();
    press(&mut ui, KeyCode::Space);
    assert!(ui.next_deadline().is_some(), "running widgets are polled");
    // Leaving the page hides the readers, which suspends the sources.
    open(&mut ui, &root, "layout");
    assert!(ui.next_deadline().is_none());
    open(&mut ui, &root, "meters");
    assert!(ui.next_deadline().is_some());
    ui.focus(&run).unwrap();
    press(&mut ui, KeyCode::Space);
    let now = ui.now();
    ui.flush(now + Duration::from_millis(50)).unwrap();
    settle(&mut ui);
    assert!(ui.next_deadline().is_none());
}

#[test]
fn the_drag_and_drop_page_moves_rows_between_lists_and_chips_into_a_bin() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "dragdrop");
    let (list_a, list_b) = (find(&ui, &root, "list-a"), find(&ui, &root, "list-b"));
    let row = find(&ui, &list_a, "Drums 1");
    let from = center_of(&ui, &row);
    let to = center_of(&ui, &list_b);
    pointer_at(
        &mut ui,
        from.0,
        from.1,
        PointerKind::Press(PointerButton::Primary),
    );
    pointer_at(&mut ui, from.0 + 6.0, from.1, PointerKind::Move);
    assert!(ui.drag_active());
    // The preview is the row itself, built again by key and mounted above the page.
    let preview = ui.inspect().drag.unwrap().preview.expect("a preview");
    assert!(ui.inspect().components.iter().any(|c| c.id == preview));
    pointer_at(&mut ui, to.0, to.1, PointerKind::Move);
    assert_eq!(ui.cursor_icon(), CursorIcon::Grabbing);
    pointer_at(
        &mut ui,
        to.0,
        to.1,
        PointerKind::Release(PointerButton::Primary),
    );
    assert!(!ui.drag_active());
    assert!(
        text(&ui, "drop-status")[0].starts_with("Move of Drums 1 to Bus B"),
        "{:?}",
        text(&ui, "drop-status")
    );
    let keys = |ui: &Runtime, list: &WidgetId| -> Vec<String> {
        ui.children(list)
            .unwrap()
            .iter()
            .map(|row| ui.key(row).unwrap().to_owned())
            .collect()
    };
    assert!(keys(&ui, &list_b).contains(&"Drums 1".to_owned()));
    assert!(!keys(&ui, &list_a).contains(&"Drums 1".to_owned()));

    // A chip is a custom source with its own payload: the open bin takes it,
    // the locked bin claims the drag to refuse it, and the lists ignore it.
    // The section is below the fold, so the page is scrolled to it first.
    let below = center_of(&ui, &find(&ui, &root, "bin-locked")).1 - 500.0;
    // Over the page's empty right side, so no list takes the wheel.
    pointer_at(
        &mut ui,
        800.0,
        300.0,
        PointerKind::Scroll(Point::new(0.0, below.max(0.0)).unwrap()),
    );
    let to = center_of(&ui, &list_b);
    let chip = center_of(&ui, &find(&ui, &root, "chip-kick"));
    let locked = center_of(&ui, &find(&ui, &root, "bin-locked"));
    pointer_at(
        &mut ui,
        chip.0,
        chip.1,
        PointerKind::Press(PointerButton::Primary),
    );
    pointer_at(&mut ui, chip.0 + 6.0, chip.1, PointerKind::Move);
    pointer_at(&mut ui, locked.0, locked.1, PointerKind::Move);
    assert_eq!(ui.cursor_icon(), CursorIcon::NoDrop);
    pointer_at(&mut ui, to.0, to.1, PointerKind::Move);
    assert_eq!(
        ui.inspect().drag.unwrap().target,
        None,
        "a list does not know chips"
    );
    pointer_at(
        &mut ui,
        to.0,
        to.1,
        PointerKind::Release(PointerButton::Primary),
    );
    let open_bin = center_of(&ui, &find(&ui, &root, "bin-open"));
    let chip = center_of(&ui, &find(&ui, &root, "chip-snare"));
    drag_between(&mut ui, chip, open_bin);
    assert!(text(&ui, "received").contains(&"Move: Snare".to_owned()));
    assert!(ui.validation_report().issues.is_empty());
    assert!(ui.next_deadline().is_none());
}

#[test]
fn the_drag_and_drop_page_moves_a_track_into_an_empty_folder() {
    let (mut ui, root) = mounted();
    ui.set_viewport(Viewport::new(960.0, 2000.0, 1.0).unwrap())
        .unwrap();
    open(&mut ui, &root, "dragdrop");
    let outline = find(&ui, &root, "outline");
    // A tree row's content carries the row's key too, so a row is its direct child.
    let row = |ui: &Runtime, key: &str| ui.find(&outline, &[key]).unwrap().unwrap();
    // Both rows lie clear of the list's edges, where a resting drag scrolls.
    let piano = center_of(&ui, &row(&ui, "Piano"));
    let archive = center_of(&ui, &row(&ui, "Archive/"));
    drag_between(&mut ui, piano, archive);
    assert!(!ui.drag_active());
    assert_eq!(
        text(&ui, "outline-status"),
        [r#"Moved Piano Into("Archive/")"#]
    );
    // The folder was expanded to show the result, with the track inside it.
    let rows: Vec<String> = ui
        .children(&outline)
        .unwrap()
        .iter()
        .map(|row| ui.key(row).unwrap().to_owned())
        .collect();
    let at = |key: &str| rows.iter().position(|row| row == key);
    assert_eq!(at("Piano"), at("Archive/").map(|archive| archive + 1));
    // A row fills its slot; its content carries the indent.
    let content_x = |key: &str| {
        let row = row(&ui, key);
        let content = ui.children(&row).unwrap()[0].clone();
        ui.bounds(&content).unwrap().unwrap().x()
    };
    assert!(
        content_x("Piano") > content_x("Archive/"),
        "indented under its folder"
    );

    // A row of the lists above carries the same payload type but belongs to
    // their model: the outline refuses it, so neither side changes.
    let list_a = find(&ui, &root, "list-a");
    let drums = center_of(&ui, &find(&ui, &list_a, "Drums 1"));
    let archive = center_of(&ui, &row(&ui, "Archive/"));
    drag_between(&mut ui, drums, archive);
    assert!(!ui.drag_active());
    assert_eq!(
        text(&ui, "outline-status"),
        [r#"Moved Piano Into("Archive/")"#]
    );
    assert!(
        ui.children(&list_a)
            .unwrap()
            .iter()
            .any(|row| ui.key(row).unwrap() == "Drums 1")
    );
    assert!(ui.validation_report().issues.is_empty());
    assert!(ui.next_deadline().is_none());
}

#[test]
fn the_collections_table_moves_a_middle_column_but_not_the_first() {
    let (mut ui, root) = mounted();
    ui.set_viewport(Viewport::new(960.0, 2000.0, 1.0).unwrap())
        .unwrap();
    open(&mut ui, &root, "collections");
    let key = |ui: &mut Runtime, code: KeyCode, alt: bool| {
        if alt {
            ui.key_input(KeyCode::AltLeft, KeyAction::Press).unwrap();
        }
        ui.key_input(code, KeyAction::Press).unwrap();
        ui.key_input(code, KeyAction::Release).unwrap();
        if alt {
            ui.key_input(KeyCode::AltLeft, KeyAction::Release).unwrap();
        }
        ui.flush(ui.now()).unwrap();
    };
    let table = find(&ui, &root, "collections-table");
    let titles = |ui: &Runtime| -> Vec<String> {
        let key = ui.key(&table).unwrap().to_owned();
        ui.inspect()
            .components
            .iter()
            .find(|component| component.key == key)
            .and_then(|component| component.details.semantics.clone())
            .unwrap()
            .items
            .iter()
            .filter_map(|item| item.name.clone())
            .collect()
    };
    let body = ui.children(&table).unwrap()[0].clone();
    ui.focus(&body).unwrap();
    key(&mut ui, KeyCode::ArrowDown, false);
    // Sample stays first: Alt with Right on it does nothing.
    key(&mut ui, KeyCode::ArrowRight, false);
    key(&mut ui, KeyCode::ArrowRight, true);
    assert_eq!(titles(&ui)[..3], ["Sample", "Square root", "Square"]);
    // Square root moves one place to the right.
    key(&mut ui, KeyCode::ArrowRight, false);
    key(&mut ui, KeyCode::ArrowRight, true);
    assert_eq!(titles(&ui)[..3], ["Sample", "Square", "Square root"]);
    assert!(ui.validation_report().issues.is_empty());
}

#[test]
fn narrow_file_browser_names_keep_the_link_suffix_and_mark_cut_errors() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "files");
    ui.set_viewport(Viewport::new(850.0, 800.0, 1.0).unwrap())
        .unwrap();
    settle(&mut ui);
    let snapshot = ui.inspect();
    let shown = |prefix: &str| {
        let name = snapshot.components.iter().find(|c| c.key == "name" &&
            matches!(c.details.properties.get("text"), Some(InspectValue::Text(text)) if text.starts_with(prefix))
        ).unwrap();
        let Some(InspectValue::Text(text)) = name.details.properties.get("shown") else {
            panic!(
                "expected truncation for {prefix} at {:?}",
                name.details.box_model.border_box
            )
        };
        text
    };
    let (head, tail) = shown("Latest project").split_once('…').unwrap();
    assert!(!head.is_empty() && !tail.is_empty() && "Latest project".ends_with(tail));
    assert!(shown("damaged.bin").ends_with('…'));
}

#[test]
fn the_file_browser_page_lists_through_a_mailbox_and_shows_failures() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "files");
    // The listing the browser asked for arrives through the mailbox.
    settle(&mut ui);
    let library = find(&ui, &root, "library");
    let entries = ui.find_descendant(&library, "entries").unwrap().unwrap();
    assert_eq!(ui.children(&entries).unwrap().len(), 10);
    ui.focus(&entries).unwrap();
    settle(&mut ui);
    press(&mut ui, KeyCode::End);
    press(&mut ui, KeyCode::Enter);
    let opened = text(&ui, "opened");
    assert!(opened[0].starts_with("Opened ") && opened[0].ends_with("SID-collection.txt"));
    // Directories come first: .cache, Drums, Latest project, Locked.
    press(&mut ui, KeyCode::Home);
    press(&mut ui, KeyCode::ArrowDown);
    press(&mut ui, KeyCode::ArrowDown);
    press(&mut ui, KeyCode::ArrowDown);
    press(&mut ui, KeyCode::Enter);
    settle(&mut ui);
    let rows: Vec<String> = ui
        .children(&entries)
        .unwrap()
        .iter()
        .map(|row| ui.key(row).unwrap().to_owned())
        .collect();
    assert_eq!(rows, ["error"], "a locked folder is an error, not empty");
    press(&mut ui, KeyCode::Backspace);
    settle(&mut ui);
    assert_eq!(ui.children(&entries).unwrap().len(), 10);
    assert_eq!(
        text(&ui, "deliveries"),
        ["Listings applied: 3; stale results dropped: 0"]
    );
    assert!(ui.validation_report().issues.is_empty());
    assert!(
        ui.next_deadline().is_none(),
        "the browser schedules nothing"
    );
}

#[test]
fn the_file_browser_page_goes_to_a_typed_file_and_leaves_hidden_ones_out() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "files");
    settle(&mut ui);
    let library = find(&ui, &root, "library");
    let entries = ui.find_descendant(&library, "entries").unwrap().unwrap();
    ui.focus(&entries).unwrap();
    let primary = |ui: &mut Runtime, key| {
        ui.key_input(KeyCode::primary(), KeyAction::Press).unwrap();
        press(ui, key);
        ui.key_input(KeyCode::primary(), KeyAction::Release)
            .unwrap();
        settle(ui);
    };
    let switch = find(&ui, &library, "show-hidden");
    pert_ui::testing::Driver::new(&mut ui)
        .click(&switch)
        .unwrap();
    settle(&mut ui);
    assert_eq!(ui.children(&entries).unwrap().len(), 8);
    primary(&mut ui, KeyCode::KeyL);
    ui.text_input("~/Drums/loop-120.wav").unwrap();
    settle(&mut ui);
    press(&mut ui, KeyCode::Enter);
    settle(&mut ui);
    let file = std::path::Path::new(crate::pages::data::files::ROOT)
        .join("Drums")
        .join("loop-120.wav");
    // Compared as a path: the separators are those of the typed one.
    let selected = text(&ui, "selected");
    let selected = selected[0].strip_prefix("Selected: ").unwrap();
    assert_eq!(std::path::Path::new(selected), file);
    assert!(ui.validation_report().issues.is_empty());
}

#[test]
fn the_file_page_saves_through_its_dialog_and_reports_the_outcome() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "file-dialog");
    settle(&mut ui);
    let preview = find(&ui, &root, "picker-preview");
    assert!(ui.bounds(&preview).unwrap().is_some());
    assert_eq!(text(&ui, "summary"), ["2 files selected"]);
    let save = find(&ui, &root, "save");
    ui.focus(&save).unwrap();
    press(&mut ui, KeyCode::Enter);
    // The dialog's listing arrives through the page's mailbox.
    settle(&mut ui);
    let dialog = find(&ui, &page(&ui, &root, "file-dialog"), "file-dialog-panel");
    let picker = find(&ui, &dialog, "picker");
    let accept = ui.find_exposed_part(&picker, "accept").unwrap().unwrap();
    ui.focus(&accept).unwrap();
    // "notes" completes to the existing notes.txt: the dialog asks first.
    press(&mut ui, KeyCode::Enter);
    assert_eq!(
        text(&ui, "dialog-result"),
        ["Open a dialog to choose something."]
    );
    let accept = ui.find_exposed_part(&picker, "accept").unwrap().unwrap();
    ui.focus(&accept).unwrap();
    press(&mut ui, KeyCode::Enter);
    settle(&mut ui);
    // Built as the page builds it, so the separators are the platform's.
    let saved = std::path::Path::new(crate::pages::data::files::ROOT)
        .join("Projects")
        .join("notes.txt");
    assert_eq!(
        text(&ui, "dialog-result"),
        [format!("Chose {} as text", saved.display())]
    );
    // The accepted session is in the memory document the page shows, under
    // the button's purpose, and the next session offers the folder as recent.
    let stored = text(&ui, "dialog-memory").join("\n");
    assert!(stored.contains("context \"save-notes\""), "{stored}");
    assert!(stored.contains("filter=\"text\""), "{stored}");
    assert!(stored.contains("recent "), "{stored}");
    let save = find(&ui, &root, "save");
    ui.focus(&save).unwrap();
    press(&mut ui, KeyCode::Enter);
    settle(&mut ui);
    assert!(ui.find_descendant(&dialog, "recent-0").unwrap().is_some());
    assert!(ui.find_descendant(&dialog, "place-1").unwrap().is_some());
    // New folder goes to the page as the host, and the folder is listed.
    let part = |ui: &Runtime, name: &str| ui.find_exposed_part(&picker, name).unwrap().unwrap();
    let rows = |ui: &Runtime| {
        let entries = ui.find_descendant(&dialog, "entries").unwrap().unwrap();
        ui.children(&entries).unwrap().len()
    };
    let create_takes = |ui: &mut Runtime| {
        let begin = part(ui, "new-folder");
        ui.focus(&begin).unwrap();
        press(ui, KeyCode::Enter);
        settle(ui);
        let field = part(ui, "folder-name");
        ui.focus(&field).unwrap();
        ui.text_input("Takes").unwrap();
        press(ui, KeyCode::Enter);
        // The answer and then the refreshed listing arrive through mailboxes.
        settle(ui);
        settle(ui);
    };
    let before = rows(&ui);
    create_takes(&mut ui);
    assert_eq!(rows(&ui), before + 1, "the created folder is listed");
    let shown = |ui: &Runtime, name: &str| {
        ui.inspect().components.iter().any(|item| {
            matches!(item.details.properties.get("text"), Some(InspectValue::Text(text)) if text == name)
        })
    };
    assert!(shown(&ui, "Takes"), "by its name");
    // The same name again is refused by the page, and said in the dialog.
    create_takes(&mut ui);
    assert_eq!(rows(&ui), before + 1);
    let said = text(&ui, "refusal").join(" ");
    assert!(said.contains("could not be created"), "{said}");
    // Escape cancels the session, also while a folder is named.
    press(&mut ui, KeyCode::Escape);
    settle(&mut ui);
    assert!(ui.validation_report().issues.is_empty());
    assert!(ui.next_deadline().is_none(), "the dialog schedules nothing");
}

#[test]
fn the_file_browser_page_keeps_a_response_its_full_mailbox_refuses() {
    use crate::pages::data::files::{ROOT, listing, send_or_keep};
    use std::{cell::RefCell, rc::Rc};
    let mut ui = crate::noto_runtime();
    let requests = Rc::new(RefCell::new(Vec::new()));
    let queue = requests.clone();
    let controller = FileBrowserController::new(
        &ui,
        ListSelection::new(&ui, SelectionMode::Single),
        [ROOT],
        move |request| queue.borrow_mut().push(request),
    )
    .unwrap();
    controller.refresh().unwrap();
    let taken: Vec<DirectoryRequest> = requests.borrow_mut().drain(..).collect();
    let mut responses = taken.into_iter().map(|request| {
        let listing = listing(request.directory());
        request.respond(listing)
    });
    let delivered = Rc::new(RefCell::new(0));
    let count = delivered.clone();
    let mailbox = ui
        .mailbox(Capacity::new(1).unwrap(), move |_, _: DirectoryResponse| {
            *count.borrow_mut() += 1;
            Ok(())
        })
        .unwrap();
    let backlog = RefCell::new(Vec::new());
    send_or_keep(&mailbox.sender(), &backlog, responses.next().unwrap());
    assert!(backlog.borrow().is_empty());
    // The mailbox holds one value: the next response waits in the backlog
    // instead of being dropped.
    send_or_keep(&mailbox.sender(), &backlog, responses.next().unwrap());
    assert_eq!(backlog.borrow().len(), 1);
    ui.flush(Duration::ZERO).unwrap();
    assert_eq!(*delivered.borrow(), 1);
}

/// Types `query` into the field of the collection filter keyed `filter`, then
/// lets its pause elapse.
fn filter_collection(ui: &mut Runtime, root: &WidgetId, filter: &str, query: &str) {
    let filter = find(ui, root, filter);
    let field = ui.find_descendant(&filter, "filter").unwrap().unwrap();
    ui.focus(&field).unwrap();
    settle(ui);
    ui.text_input(query).unwrap();
    let now = ui.inspect().at;
    ui.flush(now + Duration::from_millis(250)).unwrap();
}

#[test]
fn the_collections_filters_hide_items_and_open_matching_folders() {
    let (mut ui, root) = mounted();
    ui.set_viewport(Viewport::new(960.0, 2000.0, 1.0).unwrap())
        .unwrap();
    open(&mut ui, &root, "collections");
    let grid = find(&ui, &root, "collections-grid");
    filter_collection(&mut ui, &root, "grid-filter", "item 999");
    let shown: Vec<String> = ui
        .children(&grid)
        .unwrap()
        .iter()
        .map(|row| ui.key(row).unwrap().to_owned())
        .collect();
    // Items 999 and 9990 to 9999 match, by the text each shows.
    assert_eq!(shown.len(), 11, "{shown:?}");
    assert!(shown.contains(&"swatch-998".to_owned()));
    // Down in the field moves focus into the grid.
    press(&mut ui, KeyCode::ArrowDown);
    assert_eq!(ui.focused(), Some(grid.clone()));

    // A match two levels down shows with the folders above it, which open
    // only in the filter's layer.
    let tree = find(&ui, &root, "collections-tree");
    filter_collection(&mut ui, &root, "tree-filter", "file-7.txt");
    let rows = ui.children(&tree).unwrap().len();
    assert!(rows > 10, "{rows} rows");
    press(&mut ui, KeyCode::Escape);
    let now = ui.inspect().at;
    ui.flush(now + Duration::from_millis(250)).unwrap();
    assert_eq!(ui.children(&tree).unwrap().len(), 10, "no folder was open");
    assert!(ui.validation_report().issues.is_empty());
}

#[test]
fn the_file_browser_filters_only_listed_folders() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "files");
    settle(&mut ui);
    let library = find(&ui, &root, "library");
    let folders = ui.find_descendant(&library, "folders").unwrap().unwrap();
    let tree = ui.find_descendant(&folders, "tree").unwrap().unwrap();
    let deliveries = text(&ui, "deliveries");
    // Kicks lies in Drums, which is not listed yet: nothing matches and the
    // filter asks for no listing.
    // The page's file dialog holds a browser of its own, so look in this one.
    filter_collection(&mut ui, &library, "folders", "kick");
    settle(&mut ui);
    assert!(ui.children(&tree).unwrap().is_empty());
    assert_eq!(text(&ui, "deliveries"), deliveries);
    let details = ui
        .inspect()
        .components
        .into_iter()
        .find(|component| {
            component.key == "folders" && component.details.properties.contains_key("shown")
        })
        .unwrap()
        .details;
    assert_eq!(details.properties["shown"], InspectValue::Number(0.0));
}

#[test]
fn each_collection_reports_its_selection_changes_with_their_origin() {
    let (mut ui, root) = mounted();
    ui.set_viewport(Viewport::new(960.0, 2000.0, 1.0).unwrap())
        .unwrap();
    open(&mut ui, &root, "collections");
    assert_eq!(
        text(&ui, "grid-changes"),
        ["Grid: no selection change yet."]
    );
    for (collection, line, name) in [
        ("collections-grid", "grid-changes", "Grid"),
        ("collections-tree", "tree-changes", "Tree"),
        ("collections-table", "table-changes", "Table"),
    ] {
        let mut id = find(&ui, &root, collection);
        // A table takes focus in its body.
        if collection == "collections-table" {
            id = ui.children(&id).unwrap()[0].clone();
        }
        ui.focus(&id).unwrap();
        press(&mut ui, KeyCode::ArrowDown);
        settle(&mut ui);
        let report = text(&ui, line).join("");
        assert!(
            report.starts_with(&format!("{name}: ")) && report.ends_with("changed by you."),
            "{report}"
        );
    }
}

#[test]
fn the_file_page_creates_folders_as_a_filesystem_would() {
    use crate::pages::data::files::{ROOT, create_folder, listing_with};
    use std::path::Path;
    let folder = |parent: &Path, name: &str| FileOperation::CreateFolder {
        parent: parent.to_owned(),
        name: name.to_owned(),
    };
    let root = Path::new(ROOT);
    let mut created = Vec::new();
    create_folder(&mut created, &folder(root, "Takes")).unwrap();
    assert_eq!(created, [root.join("Takes")]);
    assert!(
        listing_with(root, &created)
            .unwrap()
            .iter()
            .any(|entry| entry.path() == root.join("Takes"))
    );
    // The created folder can be opened, and created in.
    assert!(
        listing_with(&root.join("Takes"), &created)
            .unwrap()
            .is_empty()
    );
    create_folder(&mut created, &folder(&root.join("Takes"), "One")).unwrap();
    assert_eq!(
        listing_with(&root.join("Takes"), &created).unwrap().len(),
        1
    );
    // A taken name, a folder that may not be read and one that is not there.
    let refused = |created: &mut Vec<_>, parent: &Path, name: &str| {
        create_folder(created, &folder(parent, name))
            .unwrap_err()
            .kind()
    };
    assert_eq!(
        refused(&mut created, root, "Takes"),
        FileOperationErrorKind::AlreadyExists
    );
    assert_eq!(
        refused(&mut created, root, "Drums"),
        FileOperationErrorKind::AlreadyExists
    );
    assert_eq!(
        refused(&mut created, &root.join("Locked"), "New"),
        FileOperationErrorKind::PermissionDenied
    );
    assert_eq!(
        refused(&mut created, &root.join("Nowhere"), "New"),
        FileOperationErrorKind::NotFound
    );
    assert_eq!(created.len(), 2, "a refusal creates nothing");
}

#[test]
fn synthetic_library_lists_nested_folders_built_with_platform_join() {
    use crate::pages::data::files::{ROOT, listing};
    use std::path::Path;

    let root = Path::new(ROOT);
    assert_eq!(
        listing(&root.join("Drums").join("Kicks")).unwrap().len(),
        40
    );
    assert_eq!(
        listing(&root.join("Drums").join("Snares")).unwrap().len(),
        12
    );
    assert_eq!(listing(&root.join("Synths").join("Pads")).unwrap().len(), 6);
    assert!(
        listing(&root.join("Projects").join("Mixes"))
            .unwrap()
            .is_empty()
    );
    assert!(
        listing(&root.join("Latest project").join("Mixes"))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn shadow_presets_follow_manual_edits_without_moving_the_buttons() {
    let (mut ui, root) = mounted();
    ui.set_viewport(Viewport::new(1208., 1400., 1.).unwrap())
        .unwrap();
    open(&mut ui, &root, "shadow-editor");
    let editor = page(&ui, &root, "shadow-editor");
    let preset = |ui: &Runtime, name: &str| {
        let group = ui
            .inspect()
            .components
            .into_iter()
            .find(|c| c.key == "bench-start-from")
            .unwrap();
        assert_eq!(
            group.details.properties["label"],
            InspectValue::Text(format!("Preset · {name}"))
        );
    };
    preset(&ui, "Drop shadow");
    let glow = find(&ui, &editor, "effect-glow");
    let bounds = ui.bounds(&glow).unwrap();
    for (key, name) in [
        ("lifted", "Lifted"),
        ("hard", "Hard shadow"),
        ("outline", "Outline"),
        ("drop", "Drop shadow"),
        ("glow", "Glow"),
    ] {
        let button = find(&ui, &editor, &format!("effect-{key}"));
        click(&mut ui, &button);
        preset(&ui, name);
        assert_eq!(ui.bounds(&glow).unwrap(), bounds);
    }
    let control = |ui: &Runtime, key| find(ui, &find(ui, &editor, key), "control");
    let caster = control(&ui, "bench-cast-by");
    ui.focus(&caster).unwrap();
    press(&mut ui, KeyCode::ArrowRight);
    preset(&ui, "Glow");
    let blur = control(&ui, "bench-blur-radius");
    ui.focus(&blur).unwrap();
    press(&mut ui, KeyCode::Home);
    preset(&ui, "Outline");
    press(&mut ui, KeyCode::End);
    preset(&ui, "Custom");
    press(&mut ui, KeyCode::Home);
    preset(&ui, "Outline");
    let opacity = control(&ui, "bench-opacity");
    ui.focus(&opacity).unwrap();
    press(&mut ui, KeyCode::Home);
    preset(&ui, "Custom");
    press(&mut ui, KeyCode::End);
    preset(&ui, "Outline");
    let color = control(&ui, "bench-color");
    let anchor = ui.find_exposed_part(&color, "control").unwrap().unwrap();
    click(&mut ui, &anchor);
    press(&mut ui, KeyCode::Home);
    press(&mut ui, KeyCode::Enter);
    preset(&ui, "Custom");
    assert!(ui.next_deadline().is_none());
}

#[test]
fn the_shadow_editor_applies_effects_and_casters_to_its_preview_and_code() {
    use pert_ui::{Shadow, ShadowCaster};
    let (mut ui, root) = mounted();
    ui.set_viewport(Viewport::new(1208.0, 1400.0, 1.0).unwrap())
        .unwrap();
    open(&mut ui, &root, "shadow-editor");
    let editor = page(&ui, &root, "shadow-editor");
    let cast = |ui: &mut Runtime| -> Vec<(ShadowCaster, Shadow)> {
        let scene = ui.paint().unwrap();
        scene
            .commands()
            .iter()
            .filter_map(|command| match *command {
                DrawCommand::DrawShadow { caster, shadow, .. } => Some((caster, shadow)),
                _ => None,
            })
            .collect()
    };
    let code = |ui: &Runtime| -> String {
        let lines = find(ui, &find(ui, &editor, "shadow-code"), "code-lines");
        let id = ui.inspection_id(&lines).unwrap();
        let item = ui
            .inspect()
            .components
            .into_iter()
            .find(|item| item.id == id);
        match item.and_then(|item| item.details.properties.get("code").cloned()) {
            Some(InspectValue::Text(code)) => code,
            other => panic!("no code: {other:?}"),
        }
    };
    // It starts with a drop shadow cast by the text.
    let shown = cast(&mut ui);
    assert!(
        matches!(shown.as_slice(), [(ShadowCaster::Mask { .. }, shadow)]
            if shadow.blur_radius().get() == 4.0 && shadow.offset().y() == 5.0),
        "{shown:?}"
    );
    // A glow: blurred and spread, in the primary role, in both places.
    let glow = find(&ui, &editor, "effect-glow");
    click(&mut ui, &glow);
    let shown = cast(&mut ui);
    assert!(
        matches!(shown.as_slice(), [(ShadowCaster::Mask { .. }, shadow)]
            if shadow.spread() == 2.0 && shadow.offset().x() == 0.0),
        "{shown:?}"
    );
    let shown = code(&ui);
    assert!(
        shown.contains(".with_spread(2.0)?") && shown.contains("ColorRole::Primary"),
        "{shown}"
    );
    // The next caster is the box, which casts its own shape.
    let casters = find(&ui, &find(&ui, &editor, "bench-cast-by"), "control");
    ui.focus(&casters).unwrap();
    press(&mut ui, KeyCode::ArrowRight);
    let shown = cast(&mut ui);
    assert!(
        matches!(shown.as_slice(), [(ShadowCaster::Shape { .. }, _)]),
        "{shown:?}"
    );
    // The shadow reaches past the 160-pixel card: nothing between the card
    // and the stage clips it.
    let clip = ui
        .paint()
        .unwrap()
        .commands()
        .iter()
        .find_map(|command| match *command {
            DrawCommand::DrawShadow { clip, .. } => Some(clip),
            _ => None,
        })
        .unwrap();
    assert!(clip.is_none_or(|clip| clip.width() > 200.0), "{clip:?}");
    assert!(code(&ui).contains(r#"Container::new(Column::new([]).key("content"))"#));
    press(&mut ui, KeyCode::ArrowRight);
    assert!(
        matches!(cast(&mut ui).as_slice(),[(ShadowCaster::InnerShape { .. }, shadow)]
        if shadow.spread()==2. && shadow.blur_radius().get()==12.)
    );
    let source = code(&ui);
    assert!(source.contains("p.inner_shadow_shape(rect, shape, shadow, color)"));
    assert!(source.contains("p.fill_shape") && source.contains("ColorRole::Primary"));
    let hard = find(&ui, &editor, "effect-hard");
    click(&mut ui, &hard);
    assert!(
        matches!(cast(&mut ui).as_slice(),[(ShadowCaster::InnerShape { .. }, shadow)]
        if shadow.blur_radius().get()==0. && shadow.offset().y()==4.)
    );
    assert!(code(&ui).contains("ColorRole::Secondary"));
    ui.focus(&casters).unwrap();
    // The star is a path, which casts from its coverage.
    press(&mut ui, KeyCode::ArrowRight);
    press(&mut ui, KeyCode::ArrowRight);
    let shown = cast(&mut ui);
    assert!(
        matches!(shown.as_slice(), [(ShadowCaster::Vector { .. }, _)]),
        "{shown:?}"
    );
    assert!(code(&ui).contains("VectorStyle::Fill"));
    assert!(ui.validation_report().issues.is_empty());
    assert!(ui.next_deadline().is_none(), "the editor schedules nothing");
}

#[test]
fn virtual_list_follows_appends_and_pauses_on_a_jump() {
    let (mut ui, root) = mounted();
    ui.set_viewport(Viewport::new(960., 1200., 1.).unwrap())
        .unwrap();
    open(&mut ui, &root, "virtual");
    let mut total = 100_000;
    for (action, state, row) in [
        ("follow-end", "Following", "entry-99999"),
        ("append", "Following", "entry-100009"),
        ("jump-first", "Paused", "entry-0"),
        ("append", "Paused", "entry-0"),
        ("follow-end", "Following", "entry-100019"),
        ("stop-follow", "Off", "entry-100019"),
    ] {
        let button = find(&ui, &root, action);
        click(&mut ui, &button);
        assert!(
            text(&ui, "catalog-position")[0].starts_with(state),
            "{action} {:?}",
            text(&ui, "catalog-position")
        );
        let _ = find(&ui, &root, row);
        let mounted = ui.children(&find(&ui, &root, "catalog")).unwrap().len();
        assert!(mounted < 40);
        if action == "append" {
            total += 10;
        }
        assert_eq!(
            text(&ui, "mounted-rows"),
            [format!(
                "Mounted {mounted} of 100,{:03} rows",
                total - 100_000
            )]
        );
    }
}

#[test]
fn enter_opens_the_next_sample_note_in_the_gallery() {
    let (mut ui, root) = mounted();
    ui.set_viewport(Viewport::new(960., 2000., 1.).unwrap())
        .unwrap();
    open(&mut ui, &root, "collections");
    let table = find(&ui, &root, "collections-table");
    let body = ui.children(&table).unwrap()[0].clone();
    ui.focus(&body).unwrap();
    for code in [KeyCode::Home]
        .into_iter()
        .chain(std::iter::repeat_n(KeyCode::ArrowRight, 6))
        .chain([KeyCode::Enter, KeyCode::Enter])
    {
        press(&mut ui, code);
    }
    let row = find(&ui, &body, "sample-2");
    let _ = find(&ui, &find(&ui, &row, "note"), "note-editor");
    press(&mut ui, KeyCode::Escape);
    assert_eq!(ui.focused(), Some(body));
}

#[test]
fn tracker_keeps_four_channels_from_the_first_row_to_the_last() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "tracker");
    let table = find(&ui, &root, "pattern-table");
    let body = ui.children(&table).unwrap()[0].clone();
    let check = |ui: &Runtime, key: &str| {
        let row = find(ui, &body, key);
        for col in ["row", "ch1", "ch2", "ch3", "ch4"] {
            assert!(ui.bounds(&find(ui, &row, col)).unwrap().is_some());
        }
        assert!(ui.find_descendant(&row, "ch5").unwrap().is_none());
    };
    check(&ui, "00");
    ui.focus(&body).unwrap();
    press(&mut ui, KeyCode::End);
    check(&ui, "63");
    press(&mut ui, KeyCode::Home);
    check(&ui, "00");
}
