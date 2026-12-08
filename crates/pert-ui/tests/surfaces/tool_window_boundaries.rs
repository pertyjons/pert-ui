//! Boundaries inside a tool window edge: the split between its two groups,
//! an overlay's border and resize handle, how they stack, and the split's
//! persistence and change reports.
use pert_ui::*;
use std::{cell::RefCell, rc::Rc};

type TestResult = Result<(), Box<dyn std::error::Error>>;
type Log = Rc<RefCell<Vec<ToolWindowChange>>>;

/// The logical pixels a tool window layout keeps for a panel.
const PANEL_MINIMUM: f32 = 64.0;

fn ui() -> Runtime {
    let ui = Runtime::new();
    ui.set_viewport(Viewport::new(800.0, 600.0, 1.0).unwrap())
        .unwrap();
    ui
}

fn flush(ui: &mut Runtime) {
    let now = ui.now();
    ui.flush(now).unwrap();
}

fn button(key: &str) -> Element {
    Element::new(key, Button::new(key, |_| Ok(())))
}

fn find(ui: &Runtime, root: &WidgetId, key: &str) -> WidgetId {
    ui.find_descendant(root, key)
        .unwrap()
        .unwrap_or_else(|| panic!("{key} is not mounted"))
}

fn shown(ui: &Runtime, key: &str) -> bool {
    ui.inspect()
        .components
        .iter()
        .any(|component| component.key == key && component.visible)
}

fn rect(ui: &Runtime, root: &WidgetId, key: &str) -> Rect {
    ui.bounds(&find(ui, root, key)).unwrap().unwrap()
}

fn property(ui: &Runtime, key: &str, name: &str) -> Option<InspectValue> {
    ui.inspect()
        .components
        .into_iter()
        .find(|component| component.key == key)
        .unwrap_or_else(|| panic!("no component keyed {key}"))
        .details
        .properties
        .get(name)
        .cloned()
}

fn press(ui: &mut Runtime, code: KeyCode) {
    ui.key_input(code, KeyAction::Press).unwrap();
    ui.key_input(code, KeyAction::Release).unwrap();
    flush(ui);
}

fn pointer(ui: &mut Runtime, x: f32, y: f32, kind: PointerKind) {
    ui.pointer_input(PointerEvent::new(Point::new(x, y).unwrap(), kind))
        .unwrap();
    flush(ui);
}

fn center(rect: Rect) -> (f32, f32) {
    (
        rect.x() + rect.width() / 2.0,
        rect.y() + rect.height() / 2.0,
    )
}

fn drag(ui: &mut Runtime, from: (f32, f32), by: (f32, f32)) {
    pointer(
        ui,
        from.0,
        from.1,
        PointerKind::Press(PointerButton::Primary),
    );
    pointer(ui, from.0 + by.0, from.1 + by.1, PointerKind::Move);
    pointer(
        ui,
        from.0 + by.0,
        from.1 + by.1,
        PointerKind::Release(PointerButton::Primary),
    );
}

fn window(key: &str, edge: ToolEdge) -> ToolWindow {
    ToolWindow::new(key, format!("{key} title"), button(&format!("{key}-body")))
        .icon(Icon::Folder)
        .edge(edge)
}

/// A left stripe with `files` in the start group and `notes` in the end
/// group, and a right stripe with `outline`.
fn layout() -> ToolWindowLayout {
    ToolWindowLayout::new(button("main"))
        .edge(ToolEdge::Left, EdgeMode::Stripe)
        .edge(ToolEdge::Right, EdgeMode::Stripe)
        .window(window("files", ToolEdge::Left))
        .window(window("notes", ToolEdge::Left).group(StripeGroup::End))
        .window(window("outline", ToolEdge::Right))
}

fn logged(layout: ToolWindowLayout, log: &Log) -> ToolWindowLayout {
    let log = log.clone();
    layout.on_change(move |_, change| {
        log.borrow_mut().push(change.clone());
        Ok(())
    })
}

/// Mounts `layout` with both left tool windows expanded.
fn both_open(layout: ToolWindowLayout) -> (Runtime, WidgetId, ToolWindowController, Log) {
    let mut ui = ui();
    let log = Log::default();
    let controller = ToolWindowController::new();
    let root = ui
        .mount_tree(Element::new(
            "frame",
            logged(layout, &log).controller(&controller),
        ))
        .unwrap();
    flush(&mut ui);
    controller.expand("files").unwrap();
    controller.expand("notes").unwrap();
    flush(&mut ui);
    log.borrow_mut().clear();
    (ui, root, controller, log)
}

fn share(ui: &Runtime) -> Option<f64> {
    match property(ui, "split-left", "share") {
        Some(InspectValue::Number(share)) => Some(share),
        None => None,
        other => panic!("share is {other:?}"),
    }
}

#[test]
fn two_groups_on_an_edge_are_divided_and_the_divider_moves_their_split() -> TestResult {
    let (mut ui, root, _, log) = both_open(layout());
    let (files, notes) = (rect(&ui, &root, "files"), rect(&ui, &root, "notes"));
    let split = rect(&ui, &root, "split-left");
    // Equal at first, with the divider between the two panels.
    assert_eq!(files.height(), notes.height());
    assert_eq!(files.y() + files.height(), split.y());
    assert_eq!(split.y() + split.height(), notes.y());
    assert_eq!(split.width(), files.width());
    assert_eq!(notes.y() + notes.height(), 600.0);
    assert_eq!(share(&ui), None, "the equal split is no chosen share");

    // Dragging it down grows the start group's panel by as much.
    drag(&mut ui, center(split), (0.0, 50.0));
    let (after, below) = (rect(&ui, &root, "files"), rect(&ui, &root, "notes"));
    assert_eq!(after.height(), files.height() + 50.0);
    assert_eq!(below.height(), notes.height() - 50.0);
    assert_eq!(below.y() + below.height(), 600.0);
    // Both tool windows report the new share once, as the user's.
    let room = after.height() + below.height();
    let expected = NormalizedValue::try_from(after.height() / room)?;
    let reports: Vec<_> = log
        .borrow()
        .iter()
        .map(|change| {
            (
                change.key.clone(),
                change.kind,
                change.group_split,
                change.origin,
            )
        })
        .collect();
    assert_eq!(
        reports,
        ["files", "notes"].map(|key| (
            key.to_owned(),
            ToolWindowChangeKind::Geometry,
            Some(expected),
            ChangeOrigin::User
        ))
    );

    // Escape during a drag returns to where it began and reports nothing.
    log.borrow_mut().clear();
    let (x, y) = center(rect(&ui, &root, "split-left"));
    pointer(&mut ui, x, y, PointerKind::Press(PointerButton::Primary));
    pointer(&mut ui, x, y - 120.0, PointerKind::Move);
    assert_eq!(rect(&ui, &root, "files").height(), after.height() - 120.0);
    press(&mut ui, KeyCode::Escape);
    pointer(
        &mut ui,
        x,
        y - 120.0,
        PointerKind::Release(PointerButton::Primary),
    );
    assert_eq!(rect(&ui, &root, "files").height(), after.height());
    assert!(log.borrow().is_empty());

    // Neither panel goes below the minimum.
    drag(&mut ui, (x, y), (0.0, 2000.0));
    assert_eq!(rect(&ui, &root, "notes").height(), PANEL_MINIMUM);
    let (x, y) = center(rect(&ui, &root, "split-left"));
    drag(&mut ui, (x, y), (0.0, -2000.0));
    assert_eq!(rect(&ui, &root, "files").height(), PANEL_MINIMUM);
    Ok(())
}

#[test]
fn the_split_divider_moves_with_the_keyboard_along_its_edge() -> TestResult {
    let (mut ui, root, _, log) = both_open(layout());
    let before = rect(&ui, &root, "files").height();
    ui.focus(&find(&ui, &root, "split-left"))?;
    flush(&mut ui);
    press(&mut ui, KeyCode::ArrowDown);
    assert_eq!(rect(&ui, &root, "files").height(), before + 8.0);
    press(&mut ui, KeyCode::ArrowUp);
    press(&mut ui, KeyCode::ArrowUp);
    assert_eq!(rect(&ui, &root, "files").height(), before - 8.0);
    // The keys across the edge are not the split's.
    press(&mut ui, KeyCode::ArrowRight);
    assert_eq!(rect(&ui, &root, "files").height(), before - 8.0);
    assert!(
        log.borrow()
            .iter()
            .all(|change| change.kind == ToolWindowChangeKind::Geometry
                && change.origin == ChangeOrigin::User)
    );
    assert!(!log.borrow().is_empty());
    // The divider is named.
    let name = ui
        .inspect()
        .components
        .into_iter()
        .find(|component| component.key == "split-left")
        .and_then(|component| component.details.semantics)
        .and_then(|semantics| semantics.name);
    assert_eq!(name.as_deref(), Some("Divide left tool windows"));
    Ok(())
}

#[test]
fn a_denied_resize_permission_disables_the_split() -> TestResult {
    let (mut ui, root, _, _) = both_open(
        ToolWindowLayout::new(button("main"))
            .edge(ToolEdge::Left, EdgeMode::Stripe)
            .window(window("files", ToolEdge::Left))
            .window(
                window("notes", ToolEdge::Left)
                    .group(StripeGroup::End)
                    .resizable(false),
            ),
    );
    assert_eq!(
        property(&ui, "split-left", "resizable"),
        Some(InspectValue::Bool(false))
    );
    let before = rect(&ui, &root, "files");
    let at = center(rect(&ui, &root, "split-left"));
    drag(&mut ui, at, (0.0, 50.0));
    assert_eq!(rect(&ui, &root, "files"), before);
    Ok(())
}

#[test]
fn an_overlay_has_a_border_that_resizes_it_and_keeps_it_open() -> TestResult {
    let mut ui = ui();
    let log = Log::default();
    let controller = ToolWindowController::new();
    let root = ui.mount_tree(Element::new(
        "frame",
        logged(
            ToolWindowLayout::new(button("main"))
                .edge(ToolEdge::Left, EdgeMode::Stripe)
                .window(window("files", ToolEdge::Left).overlay(true)),
            &log,
        )
        .controller(&controller),
    ))?;
    flush(&mut ui);
    assert!(!shown(&ui, "overlay-divider-left"));
    let main = rect(&ui, &root, "main");
    controller.expand("files")?;
    flush(&mut ui);
    ui.focus(&find(&ui, &root, "files-body"))?;
    flush(&mut ui);
    let files = rect(&ui, &root, "files");
    let handle = rect(&ui, &root, "overlay-divider-left");
    // The handle lies on the center along the overlay's inner side.
    assert_eq!(rect(&ui, &root, "main"), main, "the center keeps its size");
    assert_eq!(handle.x(), files.x() + files.width());
    assert_eq!((handle.y(), handle.height()), (files.y(), files.height()));
    // At rest it paints the overlay's border, flush with the overlay.
    let border = Palette::dark().color(ColorRole::PanelBorder);
    let scene = ui.paint()?;
    assert!(scene.commands().iter().any(|command| {
        matches!(command, DrawCommand::FillRect { rect, color }
            if *color == border && rect.x() == handle.x() && rect.height() == handle.height())
    }));

    // Dragging it resizes the overlay, which stays open though the press
    // took focus from its panel.
    log.borrow_mut().clear();
    drag(&mut ui, center(handle), (60.0, 0.0));
    assert!(shown(&ui, "files-body"));
    assert_eq!(rect(&ui, &root, "files").width(), files.width() + 60.0);
    assert_eq!(rect(&ui, &root, "main"), main);
    assert_eq!(
        log.borrow()
            .iter()
            .map(|change| (
                change.key.clone(),
                change.kind,
                change.extent,
                change.origin
            ))
            .collect::<Vec<_>>(),
        [(
            "files".to_owned(),
            ToolWindowChangeKind::Geometry,
            Some(files.width() + 60.0),
            ChangeOrigin::User
        )]
    );
    // The keyboard resizes it from the handle too.
    press(&mut ui, KeyCode::ArrowRight);
    assert_eq!(rect(&ui, &root, "files").width(), files.width() + 68.0);
    assert!(shown(&ui, "files-body"));
    // Focus leaving the handle for the center hides the overlay.
    ui.focus(&find(&ui, &root, "main"))?;
    flush(&mut ui);
    assert!(!shown(&ui, "files-body"));
    assert!(!shown(&ui, "overlay-divider-left"));
    Ok(())
}

#[test]
fn two_overlays_on_an_edge_share_one_extent_and_a_split() -> TestResult {
    let (mut ui, root, _, _) = both_open(
        ToolWindowLayout::new(button("main"))
            .edge(ToolEdge::Left, EdgeMode::Stripe)
            .window(
                window("files", ToolEdge::Left)
                    .overlay(true)
                    .extent(Length::new(200.0)?),
            )
            .window(
                window("notes", ToolEdge::Left)
                    .group(StripeGroup::End)
                    .overlay(true)
                    .extent(Length::new(320.0)?),
            ),
    );
    let (files, notes) = (rect(&ui, &root, "files"), rect(&ui, &root, "notes"));
    assert_eq!(files.width(), notes.width(), "one extent for the edge");
    assert!(!shown(&ui, "divider-left"), "no docked panel, no divider");
    let split = rect(&ui, &root, "split-left");
    assert_eq!(files.y() + files.height(), split.y());
    // One handle resizes both.
    let at = center(rect(&ui, &root, "overlay-divider-left"));
    drag(&mut ui, at, (40.0, 0.0));
    assert_eq!(rect(&ui, &root, "files").width(), files.width() + 40.0);
    assert_eq!(rect(&ui, &root, "notes").width(), files.width() + 40.0);
    // The split between two overlays moves without hiding them.
    drag(&mut ui, center(split), (0.0, 30.0));
    assert!(shown(&ui, "files-body") && shown(&ui, "notes-body"));
    assert_eq!(rect(&ui, &root, "files").height(), files.height() + 30.0);
    Ok(())
}

#[test]
fn an_overlay_covering_the_center_can_still_be_resized() -> TestResult {
    let mut ui = ui();
    let controller = ToolWindowController::new();
    let root = ui.mount_tree(Element::new(
        "frame",
        ToolWindowLayout::new(button("main"))
            .edge(ToolEdge::Left, EdgeMode::Stripe)
            .window(
                window("files", ToolEdge::Left)
                    .overlay(true)
                    .extent(Length::new(5000.0)?),
            )
            .window(window("tools", ToolEdge::Left).group(StripeGroup::End))
            .controller(&controller),
    ))?;
    flush(&mut ui);
    controller.expand("files")?;
    flush(&mut ui);
    let (main, files) = (rect(&ui, &root, "main"), rect(&ui, &root, "files"));
    assert_eq!(files.width(), main.width(), "it may cover the whole center");
    // Its handle lies over its last pixels and takes the pointer there.
    let handle = rect(&ui, &root, "overlay-divider-left");
    assert_eq!(handle.x() + handle.width(), main.x() + main.width());
    drag(&mut ui, center(handle), (-200.0, 0.0));
    assert_eq!(rect(&ui, &root, "files").width(), main.width() - 200.0);

    // With a floating frame open the order stays: the frame over the
    // overlay, the overlay and its handle over the center.
    controller.set_mode("tools", ToolWindowMode::Floating)?;
    controller.expand("tools")?;
    flush(&mut ui);
    let frame = rect(&ui, &root, "tools");
    let overlay = rect(&ui, &root, "files");
    assert!(frame.x() < overlay.x() + overlay.width(), "they overlap");
    let body = rect(&ui, &root, "tools-body");
    let (x, y) = center(body);
    pointer(&mut ui, x, y, PointerKind::Press(PointerButton::Primary));
    pointer(&mut ui, x, y, PointerKind::Release(PointerButton::Primary));
    assert_eq!(ui.focused(), Some(find(&ui, &root, "tools-body")));
    let handle = rect(&ui, &root, "overlay-divider-left");
    let grab = (handle.x() + handle.width() / 2.0, 590.0);
    assert!(grab.1 > frame.y() + frame.height(), "below the frame");
    drag(&mut ui, grab, (-40.0, 0.0));
    assert_eq!(rect(&ui, &root, "files").width(), overlay.width() - 40.0);
    Ok(())
}

#[test]
fn the_split_is_saved_and_restored_and_reported() -> TestResult {
    let (mut ui, root, _, log) = both_open(layout());
    // The equal split is not written.
    let saved = ui.capture_workspace()?;
    let (_, state) = saved.entries().next().unwrap();
    assert!(state.get("splits").is_none());
    let equal = rect(&ui, &root, "files").height();

    let at = center(rect(&ui, &root, "split-left"));
    drag(&mut ui, at, (0.0, 80.0));
    let chosen = rect(&ui, &root, "files").height();
    let saved = ui.capture_workspace()?;
    let (_, state) = saved.entries().next().unwrap();
    let number = state
        .map("splits")?
        .get("left")
        .and_then(WorkspaceValue::as_number)
        .expect("the left edge's share");
    assert_eq!(Some(number), share(&ui));
    assert_eq!(state.map("splits")?.len(), 1, "only the chosen edge");

    // Move it elsewhere, then restore: the saved share returns, reported on
    // both expanded tool windows as a restore, and captures the same again.
    let at = center(rect(&ui, &root, "split-left"));
    drag(&mut ui, at, (0.0, -150.0));
    log.borrow_mut().clear();
    let decoded = Workspace::decode(&saved.encode())?;
    assert!(ui.restore_workspace(&decoded)?.is_complete());
    flush(&mut ui);
    assert_eq!(rect(&ui, &root, "files").height(), chosen);
    assert_eq!(ui.capture_workspace()?.encode(), saved.encode());
    let reports: Vec<_> = log
        .borrow()
        .iter()
        .map(|change| (change.key.clone(), change.kind, change.origin))
        .collect();
    assert_eq!(
        reports,
        ["files", "notes"].map(|key| (
            key.to_owned(),
            ToolWindowChangeKind::Geometry,
            ChangeOrigin::Restore
        ))
    );

    // A document without the field restores the equal split.
    let (key, state) = saved.entries().next().unwrap();
    let mut without = ViewState::new("tool-windows")?;
    for name in [
        "expanded", "extents", "edges", "groups", "order", "overlay", "modes", "names",
    ] {
        if let Some(value) = state.get(name) {
            without = without.with(name, value.clone())?;
        }
    }
    let document = Workspace::new(*saved.settings(), [(key.clone(), without.clone())])?;
    assert!(ui.restore_workspace(&document)?.is_complete());
    flush(&mut ui);
    assert_eq!(rect(&ui, &root, "files").height(), equal);
    assert_eq!(share(&ui), None);

    // Rejected whole: a share outside 0..=1, a name that is no edge, a value
    // that is no number, and an edge that holds nothing.
    for (edge, value, expected) in [
        (
            "left",
            WorkspaceValue::number(1.5)?,
            RestoreRejection::OutOfRange("splits".to_owned()),
        ),
        (
            "left",
            WorkspaceValue::number(-0.1)?,
            RestoreRejection::OutOfRange("splits".to_owned()),
        ),
        (
            "middle",
            WorkspaceValue::number(0.5)?,
            RestoreRejection::Unresolved("middle".to_owned()),
        ),
        (
            "left",
            WorkspaceValue::flag(true),
            RestoreRejection::Value("splits".to_owned()),
        ),
        (
            "top",
            WorkspaceValue::number(0.5)?,
            RestoreRejection::OutOfRange("splits".to_owned()),
        ),
    ] {
        let state = without.clone().with(
            "splits",
            WorkspaceValue::map([(edge.to_owned(), value.clone())])?,
        )?;
        let document = Workspace::new(*saved.settings(), [(key.clone(), state)])?;
        let report = ui.restore_workspace(&document)?;
        assert_eq!(
            report.rejected().next().map(|(_, rejection)| rejection),
            Some(&expected),
            "{edge} {value:?}"
        );
        flush(&mut ui);
        assert_eq!(rect(&ui, &root, "files").height(), equal, "nothing changed");
    }
    Ok(())
}

#[test]
fn a_restored_split_with_one_group_collapsed_is_reported_on_the_other() -> TestResult {
    let (mut ui, root, controller, log) = both_open(layout());
    let at = center(rect(&ui, &root, "split-left"));
    drag(&mut ui, at, (0.0, 80.0));
    let saved = ui.capture_workspace()?;
    // A document that collapses one group and names no split.
    let (key, state) = saved.entries().next().unwrap();
    let mut one = ViewState::new("tool-windows")?;
    for name in ["extents", "edges", "groups", "order", "overlay", "modes"] {
        if let Some(value) = state.get(name) {
            one = one.with(name, value.clone())?;
        }
    }
    let one = one.with(
        "expanded",
        WorkspaceValue::map([
            ("files".to_owned(), WorkspaceValue::flag(true)),
            ("notes".to_owned(), WorkspaceValue::flag(false)),
            ("outline".to_owned(), WorkspaceValue::flag(false)),
        ])?,
    )?;
    // Without the field: the split returns to equal, reported on `files`,
    // the one tool window left expanded on the edge.
    log.borrow_mut().clear();
    let document = Workspace::new(*saved.settings(), [(key.clone(), one)])?;
    assert!(ui.restore_workspace(&document)?.is_complete());
    flush(&mut ui);
    assert!(!controller.is_expanded("notes")?);
    let geometry: Vec<_> = log
        .borrow()
        .iter()
        .filter(|change| change.kind == ToolWindowChangeKind::Geometry)
        .map(|change| (change.key.clone(), change.group_split))
        .collect();
    assert_eq!(geometry, [("files".to_owned(), None)]);
    assert!(!shown(&ui, "split-left"));
    Ok(())
}

#[test]
fn the_new_dividers_keys_are_reserved() {
    for key in ["split-left", "overlay-divider-bottom"] {
        let mut ui = ui();
        let result = ui.mount_tree(Element::new(
            "frame",
            ToolWindowLayout::new(button("main"))
                .edge(ToolEdge::Left, EdgeMode::Stripe)
                .window(ToolWindow::new(key, "Taken", button("body")).edge(ToolEdge::Left)),
        ));
        assert!(result.is_err(), "{key} is the layout's own");
    }
}

/// The fields of `state` a restore requires or these tests keep, without
/// `splits` and `expanded`.
fn without_splits(state: &ViewState) -> Result<ViewState, Box<dyn std::error::Error>> {
    let mut kept = ViewState::new("tool-windows")?;
    for name in ["extents", "edges", "groups", "order", "overlay", "modes"] {
        if let Some(value) = state.get(name) {
            kept = kept.with(name, value.clone())?;
        }
    }
    Ok(kept)
}

fn expanded(keys: &[(&str, bool)]) -> Result<WorkspaceValue, Box<dyn std::error::Error>> {
    Ok(WorkspaceValue::map(keys.iter().map(|(key, open)| {
        ((*key).to_owned(), WorkspaceValue::flag(*open))
    }))?)
}

#[test]
fn the_right_and_bottom_edges_mirror_the_handles_and_turn_the_split() -> TestResult {
    let mut ui = ui();
    let controller = ToolWindowController::new();
    let root = ui.mount_tree(Element::new(
        "frame",
        ToolWindowLayout::new(button("main"))
            .edge(ToolEdge::Right, EdgeMode::Stripe)
            .edge(ToolEdge::Bottom, EdgeMode::Stripe)
            .window(window("outline", ToolEdge::Right).overlay(true))
            .window(window("log", ToolEdge::Bottom))
            .window(window("out", ToolEdge::Bottom).group(StripeGroup::End))
            .controller(&controller),
    ))?;
    flush(&mut ui);
    for key in ["outline", "log", "out"] {
        controller.expand(key)?;
    }
    flush(&mut ui);
    // A right overlay's handle lies on its left and grows it leftwards.
    let outline = rect(&ui, &root, "outline");
    let handle = rect(&ui, &root, "overlay-divider-right");
    assert_eq!(handle.x() + handle.width(), outline.x());
    let at = center(handle);
    drag(&mut ui, at, (-50.0, 0.0));
    assert_eq!(rect(&ui, &root, "outline").width(), outline.width() + 50.0);
    assert!(shown(&ui, "outline-body"));
    ui.focus(&find(&ui, &root, "overlay-divider-right"))?;
    flush(&mut ui);
    press(&mut ui, KeyCode::ArrowLeft);
    assert_eq!(rect(&ui, &root, "outline").width(), outline.width() + 58.0);

    // A bottom edge's panels lie side by side; its split moves sideways.
    let (log, out) = (rect(&ui, &root, "log"), rect(&ui, &root, "out"));
    let split = rect(&ui, &root, "split-bottom");
    assert_eq!(log.width(), out.width());
    assert_eq!(log.x() + log.width(), split.x());
    assert_eq!(split.x() + split.width(), out.x());
    assert_eq!(split.height(), log.height());
    drag(&mut ui, center(split), (70.0, 0.0));
    assert_eq!(rect(&ui, &root, "log").width(), log.width() + 70.0);
    ui.focus(&find(&ui, &root, "split-bottom"))?;
    flush(&mut ui);
    // The split is kept as a share of the edge, so a step lands within
    // rounding of a whole pixel.
    press(&mut ui, KeyCode::ArrowLeft);
    let stepped = rect(&ui, &root, "log").width();
    assert!((stepped - (log.width() + 62.0)).abs() < 0.001, "{stepped}");
    press(&mut ui, KeyCode::ArrowDown);
    assert_eq!(rect(&ui, &root, "log").width(), stepped);
    Ok(())
}

#[test]
fn a_docked_panel_beside_an_overlay_is_no_pair() -> TestResult {
    let (ui, root, _, _) = both_open(
        ToolWindowLayout::new(button("main"))
            .edge(ToolEdge::Left, EdgeMode::Stripe)
            .window(window("files", ToolEdge::Left))
            .window(
                window("notes", ToolEdge::Left)
                    .group(StripeGroup::End)
                    .overlay(true),
            ),
    );
    assert!(!shown(&ui, "split-left"));
    assert!(shown(&ui, "divider-left") && shown(&ui, "overlay-divider-left"));
    let (files, notes) = (rect(&ui, &root, "files"), rect(&ui, &root, "notes"));
    assert_eq!(files.height(), 600.0);
    assert_eq!(notes.height(), 600.0);
    assert!(notes.x() >= files.x() + files.width(), "over the center");
    Ok(())
}

#[test]
fn an_edge_too_short_for_two_minimums_is_shared_equally() -> TestResult {
    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(800.0, 110.0, 1.0)?)?;
    let controller = ToolWindowController::new();
    let root = ui.mount_tree(Element::new("frame", layout().controller(&controller)))?;
    flush(&mut ui);
    controller.expand("files")?;
    controller.expand("notes")?;
    flush(&mut ui);
    let before = rect(&ui, &root, "files");
    assert_eq!(before.height(), rect(&ui, &root, "notes").height());
    assert!(before.height() < PANEL_MINIMUM);
    let at = center(rect(&ui, &root, "split-left"));
    drag(&mut ui, at, (0.0, 20.0));
    assert_eq!(rect(&ui, &root, "files"), before, "nothing to move");
    Ok(())
}

#[test]
fn a_restore_is_busy_while_a_split_or_an_overlay_is_resized() -> TestResult {
    let (mut ui, root, _, _) = both_open(
        ToolWindowLayout::new(button("main"))
            .edge(ToolEdge::Left, EdgeMode::Stripe)
            .window(window("files", ToolEdge::Left).overlay(true))
            .window(
                window("notes", ToolEdge::Left)
                    .group(StripeGroup::End)
                    .overlay(true),
            ),
    );
    let saved = ui.capture_workspace()?;
    for divider in ["split-left", "overlay-divider-left"] {
        let (x, y) = center(rect(&ui, &root, divider));
        pointer(&mut ui, x, y, PointerKind::Press(PointerButton::Primary));
        pointer(&mut ui, x + 20.0, y + 20.0, PointerKind::Move);
        let report = ui.restore_workspace(&saved)?;
        assert_eq!(
            report.rejected().next().map(|(_, rejection)| rejection),
            Some(&RestoreRejection::Busy),
            "{divider}"
        );
        pointer(
            &mut ui,
            x + 20.0,
            y + 20.0,
            PointerKind::Release(PointerButton::Primary),
        );
        assert!(ui.restore_workspace(&saved)?.is_complete(), "{divider}");
        flush(&mut ui);
    }
    Ok(())
}

#[test]
fn a_split_restores_its_document_number_exactly_and_silently_when_none_is_expanded() -> TestResult {
    let (mut ui, _, controller, log) = both_open(layout());
    controller.collapse("files")?;
    controller.collapse("notes")?;
    flush(&mut ui);
    log.borrow_mut().clear();
    let saved = ui.capture_workspace()?;
    let (key, state) = saved.entries().next().unwrap();
    // 0.3 is no exact single-precision number.
    let document = without_splits(state)?
        .with(
            "expanded",
            expanded(&[("files", false), ("notes", false), ("outline", false)])?,
        )?
        .with(
            "splits",
            WorkspaceValue::map([("left".to_owned(), WorkspaceValue::number(0.3)?)])?,
        )?;
    let document = Workspace::new(*saved.settings(), [(key.clone(), document)])?;
    assert!(ui.restore_workspace(&document)?.is_complete());
    flush(&mut ui);
    assert!(
        log.borrow().is_empty(),
        "nothing expanded, nothing reported"
    );
    let captured = ui.capture_workspace()?;
    let (_, state) = captured.entries().next().unwrap();
    assert_eq!(
        state
            .map("splits")?
            .get("left")
            .and_then(WorkspaceValue::as_number),
        Some(0.3)
    );
    // Expanding both shows the restored share.
    controller.expand("files")?;
    controller.expand("notes")?;
    flush(&mut ui);
    assert_eq!(share(&ui), Some(f64::from(0.3_f32)));
    Ok(())
}

#[test]
fn a_restore_reports_each_change_with_the_split_it_leaves() -> TestResult {
    let (mut ui, root, _, log) = both_open(layout());
    let at = center(rect(&ui, &root, "split-left"));
    drag(&mut ui, at, (0.0, 80.0));
    let saved = ui.capture_workspace()?;
    let (key, state) = saved.entries().next().unwrap();
    // The document collapses `notes` and names no split.
    let document = without_splits(state)?.with(
        "expanded",
        expanded(&[("files", true), ("notes", false), ("outline", false)])?,
    )?;
    let document = Workspace::new(*saved.settings(), [(key.clone(), document)])?;
    log.borrow_mut().clear();
    assert!(ui.restore_workspace(&document)?.is_complete());
    flush(&mut ui);
    assert!(!log.borrow().is_empty());
    assert!(
        log.borrow()
            .iter()
            .all(|change| change.group_split.is_none()),
        "{:?}",
        log.borrow()
    );
    Ok(())
}

#[test]
fn a_handle_keeps_only_its_own_edge_s_overlay_open_and_not_once_disabled() -> TestResult {
    let mut ui = ui();
    let resizable = ui.signal(true);
    let controller = ToolWindowController::new();
    let root = ui.mount_tree(Element::new(
        "frame",
        ToolWindowLayout::new(button("main"))
            .edge(ToolEdge::Left, EdgeMode::Stripe)
            .edge(ToolEdge::Right, EdgeMode::Stripe)
            .resizable(resizable.read_only())
            .window(window("files", ToolEdge::Left).overlay(true))
            .window(window("outline", ToolEdge::Right).overlay(true))
            .controller(&controller),
    ))?;
    flush(&mut ui);
    controller.expand("files")?;
    controller.expand("outline")?;
    flush(&mut ui);
    ui.focus(&find(&ui, &root, "files-body"))?;
    flush(&mut ui);
    // Focus moves to the other edge's handle: the left overlay hides, the
    // right one, which focus never entered, stays.
    ui.focus(&find(&ui, &root, "overlay-divider-right"))?;
    flush(&mut ui);
    assert!(!shown(&ui, "files-body"));
    assert!(shown(&ui, "outline-body"));

    // Focus in the right overlay, then on its handle: it stays open. The
    // handle is disabled under focus; focus moving on then hides it.
    ui.focus(&find(&ui, &root, "outline-body"))?;
    flush(&mut ui);
    ui.focus(&find(&ui, &root, "overlay-divider-right"))?;
    flush(&mut ui);
    assert!(shown(&ui, "outline-body"));
    resizable.set(false)?;
    flush(&mut ui);
    ui.focus(&find(&ui, &root, "main"))?;
    flush(&mut ui);
    assert!(!shown(&ui, "outline-body"));
    Ok(())
}
